// Metadatos EXIF compatibles con stickers de WhatsApp.
// No se dibuja ninguna marca sobre los píxeles: el autor se almacena dentro
// del contenedor WebP, en el campo sticker-pack-publisher.

const DEFAULT_PACK_ID = 'idkchat-stickers'
const DEFAULT_PACK_NAME = 'IDKChat'
const DEFAULT_PUBLISHER = 'IDKChat'

function writeU24(buffer, offset, value) {
    buffer[offset] = value & 0xff
    buffer[offset + 1] = (value >>> 8) & 0xff
    buffer[offset + 2] = (value >>> 16) & 0xff
}

function makeChunk(type, payload) {
    const header = Buffer.alloc(8)
    header.write(type, 0, 4, 'ascii')
    header.writeUInt32LE(payload.length, 4)
    const padding = payload.length & 1 ? Buffer.from([0]) : Buffer.alloc(0)
    return Buffer.concat([header, payload, padding])
}

function readChunks(webp) {
    if (!Buffer.isBuffer(webp) || webp.length < 20 ||
        webp.toString('ascii', 0, 4) !== 'RIFF' ||
        webp.toString('ascii', 8, 12) !== 'WEBP' ||
        webp.readUInt32LE(4) + 8 !== webp.length) {
        throw new Error('el archivo no es un contenedor WebP RIFF válido')
    }

    const chunks = []
    for (let offset = 12; offset < webp.length;) {
        if (webp.length - offset < 8) throw new Error('cabecera de chunk WebP incompleta')
        const type = webp.toString('ascii', offset, offset + 4)
        const size = webp.readUInt32LE(offset + 4)
        const start = offset + 8
        const end = start + size
        const next = end + (size & 1)
        if (end > webp.length || next > webp.length) throw new Error(`chunk WebP ${type} truncado`)
        chunks.push({ type, data: Buffer.from(webp.subarray(start, end)) })
        offset = next
    }
    if (chunks.length === 0) throw new Error('el WebP no contiene chunks de imagen')
    return chunks
}

function imageDimensions(chunks) {
    const vp8 = chunks.find((item) => item.type === 'VP8 ')
    if (vp8 && vp8.data.length >= 10 &&
        vp8.data[3] === 0x9d && vp8.data[4] === 0x01 && vp8.data[5] === 0x2a) {
        return {
            width: vp8.data.readUInt16LE(6) & 0x3fff,
            height: vp8.data.readUInt16LE(8) & 0x3fff
        }
    }

    const vp8l = chunks.find((item) => item.type === 'VP8L')
    if (vp8l && vp8l.data.length >= 5 && vp8l.data[0] === 0x2f) {
        const b1 = vp8l.data[1]
        const b2 = vp8l.data[2]
        const b3 = vp8l.data[3]
        const b4 = vp8l.data[4]
        return {
            width: 1 + (b1 | ((b2 & 0x3f) << 8)),
            height: 1 + ((b2 >>> 6) | (b3 << 2) | ((b4 & 0x0f) << 10))
        }
    }

    throw new Error('no se pudieron leer las dimensiones del WebP para añadir EXIF')
}

function buildExifJson(options = {}) {
    const id = (options.id || DEFAULT_PACK_ID).trim()
    const name = (options.name || DEFAULT_PACK_NAME).trim()
    const publisher = (options.author || DEFAULT_PUBLISHER).trim()
    for (const [label, value] of [['STICKER_PACK_ID', id], ['STICKER_PACK_NAME', name], ['STICKER_PACK_AUTHOR', publisher]]) {
        if (!value || Array.from(value).length > 128 || /[\u0000-\u001f\u007f]/u.test(value)) {
            throw new Error(`${label} debe contener entre 1 y 128 caracteres válidos`)
        }
    }

    // WhatsApp espera estos nombres en el JSON almacenado en el chunk EXIF.
    return Buffer.from(JSON.stringify({
        'sticker-pack-id': id,
        'sticker-pack-name': name,
        'sticker-pack-publisher': publisher,
        emojis: []
    }), 'utf8')
}

function makeExifChunk(options) {
    const json = buildExifJson(options)
    // Cabecera TIFF little-endian + IFD de WhatsApp (tag 0x5741).
    // El JSON comienza en el offset 22 y su longitud ocupa el campo count.
    const tiffHeader = Buffer.from([
        0x49, 0x49, 0x2a, 0x00, 0x08, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x41, 0x57, 0x07, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x16, 0x00, 0x00, 0x00
    ])
    tiffHeader.writeUInt32LE(json.length, 14)
    return makeChunk('EXIF', Buffer.concat([tiffHeader, json]))
}

/** Añade o reemplaza el autor del sticker sin modificar sus píxeles. */
export function addWhatsAppStickerMetadata(webp, options) {
    const chunks = readChunks(webp)
    const vp8xIndex = chunks.findIndex((item) => item.type === 'VP8X')

    // WhatsApp requiere el flag EXIF de VP8X. Los WebP simples necesitan ser
    // promovidos al contenedor extendido antes de poder llevar metadatos.
    if (vp8xIndex >= 0) {
        const vp8x = chunks[vp8xIndex]
        if (vp8x.data.length !== 10 || vp8xIndex !== 0) throw new Error('cabecera VP8X inválida para metadatos')
        vp8x.data[0] |= 0x08
    } else {
        const { width, height } = imageDimensions(chunks)
        if (!Number.isInteger(width) || !Number.isInteger(height) || width < 1 || height < 1 || width > 16384 || height > 16384) {
            throw new Error('dimensiones WebP fuera de rango para metadatos')
        }
        const vp8x = Buffer.alloc(10)
        vp8x[0] = 0x08 // EXIF metadata present
        if (chunks.some((item) => item.type === 'ALPH') || ((chunks.find((item) => item.type === 'VP8L')?.data[4] ?? 0) & 0x10)) {
            vp8x[0] |= 0x10 // alpha channel present
        }
        writeU24(vp8x, 4, width - 1)
        writeU24(vp8x, 7, height - 1)
        chunks.unshift({ type: 'VP8X', data: vp8x })
    }

    // Evita metadatos antiguos o duplicados; el sello de IDKBOT reemplaza el
    // que pudiera venir en un sticker recibido y luego reenviado con .s.
    const preserved = chunks.filter((item) => item.type !== 'EXIF')
    const exif = makeExifChunk(options)
    const xmpIndex = preserved.findIndex((item) => item.type === 'XMP ')
    if (xmpIndex >= 0) preserved.splice(xmpIndex, 0, { type: 'EXIF', data: exif.subarray(8, 8 + exif.readUInt32LE(4)) })
    else preserved.push({ type: 'EXIF', data: exif.subarray(8, 8 + exif.readUInt32LE(4)) })

    const body = Buffer.concat(preserved.map((item) => makeChunk(item.type, item.data)))
    const header = Buffer.alloc(12)
    header.write('RIFF', 0, 4, 'ascii')
    header.write('WEBP', 8, 4, 'ascii')
    const result = Buffer.concat([header, body])
    result.writeUInt32LE(result.length - 8, 4)
    return result
}

/** Devuelve los valores efectivos, útil para diagnóstico y pruebas. */
export function stickerMetadataConfig() {
    return Object.freeze({
        id: options.id || DEFAULT_PACK_ID,
        name: options.name || DEFAULT_PACK_NAME,
        author: options.author || DEFAULT_PUBLISHER
    })
}
