import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { spawn } from 'node:child_process'
import protobuf from 'protobufjs/minimal.js'
import { generateWAMessageFromContent, prepareWAMessageMedia, proto } from '@whiskeysockets/baileys'

const { Reader } = protobuf
const patchMark = Symbol.for('sharecode.sticker-audio.proto26')
const parentPatchMark = Symbol.for('sharecode.sticker-audio.parent-proto26')

function patchStickerAudioProto() {
  const Message = proto.Message
  const StickerMessage = Message.StickerMessage

  if (!Message[parentPatchMark]) {
    const encodeMessage = Message.encode
    Message.encode = function (message, writer) {
      const output = encodeMessage.call(this, message, writer)
      if (message?.stickerMessage?.audioMessage) {
        const sticker = StickerMessage.encode(message.stickerMessage).finish()
        output.uint32(210).bytes(sticker)
      }
      return output
    }
    Object.defineProperty(Message, parentPatchMark, { value: true })
  }

  if (StickerMessage[patchMark]) return
  StickerMessage.prototype.audioMessage = null
  Object.defineProperty(StickerMessage.prototype, '_audio', {
    configurable: true,
    get() { return this.audioMessage == null ? undefined : 'audioMessage' },
    set(value) { if (value !== 'audioMessage') delete this.audioMessage },
  })

  const fromObject = StickerMessage.fromObject
  StickerMessage.fromObject = function (value) {
    const sticker = fromObject.call(this, value)
    if (value?.audioMessage && !sticker.audioMessage) {
      sticker.audioMessage = Message.AudioMessage.fromObject(value.audioMessage)
    }
    return sticker
  }

  const decode = StickerMessage.decode
  StickerMessage.decode = function (data, length, endTag) {
    const bytes = data instanceof Reader
      ? data.buf.subarray(data.pos, length == null ? data.len : data.pos + length)
      : length == null ? data : data.subarray(0, length)
    const reader = Reader.create(bytes)
    let audioMessage
    while (reader.pos < reader.len) {
      const tag = reader.uint32()
      if ((tag >>> 3) === 26 && (tag & 7) === 2) {
        audioMessage = Message.AudioMessage.decode(reader, reader.uint32())
      } else reader.skipType(tag & 7)
    }
    const sticker = decode.call(this, data, length, endTag)
    if (audioMessage) sticker.audioMessage = audioMessage
    return sticker
  }

  const encodeSticker = StickerMessage.encode
  StickerMessage.encode = function (message, writer) {
    const output = encodeSticker.call(this, message, writer)
    if (message?.audioMessage) {
      Message.AudioMessage.encode(message.audioMessage, output.uint32(210).fork()).ldelim()
    }
    return output
  }

  const toObject = StickerMessage.toObject
  StickerMessage.toObject = function (message, options) {
    const object = toObject.call(this, message, options)
    if (message?.audioMessage) {
      object.audioMessage = Message.AudioMessage.toObject(message.audioMessage, options)
      if (options?.oneofs) object._audio = 'audioMessage'
    }
    return object
  }

  Object.defineProperty(StickerMessage, patchMark, { value: true })
}

function run(command, args, capture = false) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, { windowsHide: true })
    const output = []
    const errors = []
    if (capture) child.stdout.on('data', chunk => output.push(chunk))
    child.stderr.on('data', chunk => errors.push(chunk))
    child.on('error', reject)
    child.on('close', code => {
      if (code !== 0) return reject(new Error(Buffer.concat(errors).toString().trim() || `${command} salió con código ${code}`))
      resolve(Buffer.concat(output).toString().trim())
    })
  })
}

const ffmpeg = process.platform === 'win32' ? 'ffmpeg.exe' : 'ffmpeg'
const ffprobe = process.platform === 'win32' ? 'ffprobe.exe' : 'ffprobe'

async function convertVideo(input, stickerPath, audioPath) {
  const hasAudio = Boolean(await run(ffprobe, [
    '-v', 'error', '-select_streams', 'a:0', '-show_entries', 'stream=index', '-of', 'csv=p=0', input,
  ], true))
  const stickerJob = run(ffmpeg, [
    '-v', 'error', '-y', '-i', input, '-t', '5', '-an',
    '-vf', 'fps=8,scale=512:512:force_original_aspect_ratio=decrease,pad=512:512:(ow-iw)/2:(oh-ih)/2:color=0x00000000,setsar=1',
    '-c:v', 'libwebp', '-loop', '0', '-q:v', '50', '-compression_level', '3', stickerPath,
  ])
  const audioJob = hasAudio ? run(ffmpeg, [
    '-v', 'error', '-y', '-i', input, '-map', '0:a:0', '-vn', '-t', '4', '-ac', '1', '-ar', '48000',
    '-c:a', 'libopus', '-b:a', '64k', '-vbr', 'on', '-f', 'ogg', audioPath,
  ]) : Promise.resolve()
  await Promise.all([stickerJob, audioJob])
  return hasAudio
}

async function sendStickerAudio(conn, chat, sticker, audio, quoted) {
  patchStickerAudioProto()
  const mediaOptions = {
    upload: conn.waUploadToServer,
    logger: conn.logger || console,
    options: conn.config?.options,
  }
  const stickerMedia = { sticker, isAnimated: true }
  const media = audio
    ? await Promise.all([
        prepareWAMessageMedia(stickerMedia, mediaOptions),
        prepareWAMessageMedia({ audio, mimetype: 'audio/ogg; codecs=opus', ptt: true }, mediaOptions),
      ])
    : [await prepareWAMessageMedia(stickerMedia, mediaOptions)]
  if (audio) media[0].stickerMessage.audioMessage = proto.Message.AudioMessage.fromObject(media[1].audioMessage)
  const outgoing = generateWAMessageFromContent(chat, media[0], {
    quoted,
    userJid: conn.user?.id,
    timestamp: new Date(),
  })
  await conn.relayMessage(chat, outgoing.message, { messageId: outgoing.key.id })
}

const handler = async (m, { conn }) => {
  const quoted = m.quoted
  if (!quoted || quoted.mtype !== 'videoMessage') {
    return conn.reply(m.chat, 'Respondé a un video con %s2 para crear un sticker con audio.', m)
  }
  const video = await quoted.download()
  if (!Buffer.isBuffer(video) || !video.length) throw new Error('No se pudo descargar el video citado.')

  const directory = await mkdtemp(path.join(os.tmpdir(), 'sticker-audio-'))
  try {
    const input = path.join(directory, 'video.mp4')
    const stickerPath = path.join(directory, 'sticker.webp')
    const audioPath = path.join(directory, 'audio.ogg')
    await writeFile(input, video)
    const hasAudio = await convertVideo(input, stickerPath, audioPath)
    const sticker = await readFile(stickerPath)
    if (sticker.length > 500 * 1024) throw new Error('El sticker supera los 500 KB; probá con un video más corto.')
    const audio = hasAudio ? await readFile(audioPath) : null
    await sendStickerAudio(conn, m.chat, sticker, audio, m)
  } finally {
    await rm(directory, { recursive: true, force: true }).catch(() => {})
  }
}

handler.help = ['s2 (responde a un video)']
handler.tags = ['sticker']
handler.command = ['s2', 'sticker2']
export default handler
