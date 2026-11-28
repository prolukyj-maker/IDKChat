function u24(data, offset) {
    return data[offset] | (data[offset + 1] << 8) | (data[offset + 2] << 16)
}
function putU24(data, offset, value) {
    data[offset] = value & 0xff
    data[offset + 1] = (value >>> 8) & 0xff
    data[offset + 2] = (value >>> 16) & 0xff
}
function u32(data, offset) { return data.readUInt32LE(offset) }
function chunk(type, payload) {
    const header = Buffer.alloc(8)
    header.write(type, 0, 4, 'ascii')
    header.writeUInt32LE(payload.length, 4)
    const pad = payload.length & 1 ? Buffer.from([0]) : Buffer.alloc(0)
    return Buffer.concat([header, payload, pad])
}

/**
 * Extrae el bitstream del primer fotograma de un WebP animado. El resultado
 * es un WebP estático y la composición del lienzo la termina haciendo FFmpeg.
 */
export function firstFrameAnimatedWebP(data) {
    if (!Buffer.isBuffer(data) || data.length < 12 || data.toString('ascii', 0, 4) !== 'RIFF' || data.toString('ascii', 8, 12) !== 'WEBP') return null
    const riffSize = u32(data, 4) + 8
    if (riffSize !== data.length) throw new Error('contenedor WebP RIFF truncado o con tamaño inválido')

    let vp8x = null
    let anim = null
    let firstAnmf = null
    for (let pos = 12; pos < riffSize;) {
        if (riffSize - pos < 8) throw new Error('cabecera de chunk WebP incompleta')
        const type = data.toString('ascii', pos, pos + 4)
        const size = u32(data, pos + 4)
        const start = pos + 8
        const end = start + size
        if (end > riffSize) throw new Error(`chunk WebP ${type} excede el contenedor`)
        const payload = data.subarray(start, end)
        if (type === 'VP8X') {
            if (vp8x || size !== 10) throw new Error('cabecera VP8X inválida')
            vp8x = payload
        } else if (type === 'ANIM') {
            if (anim || size !== 6) throw new Error('chunk ANIM inválido')
            anim = payload
        } else if (type === 'ANMF' && firstAnmf === null) {
            firstAnmf = payload
        }
        pos = end + (size & 1)
        if (pos > riffSize) throw new Error('padding de chunk WebP incompleto')
    }
    if (firstAnmf === null) return null
    if (!vp8x || !anim || firstAnmf.length < 24 || (vp8x[0] & 0x02) === 0) {
        throw new Error('WebP animado sin cabeceras VP8X/ANIM/ANMF válidas')
    }

    const canvasWidth = u24(vp8x, 4) + 1
    const canvasHeight = u24(vp8x, 7) + 1
    const x = u24(firstAnmf, 0) * 2
    const y = u24(firstAnmf, 3) * 2
    const width = u24(firstAnmf, 6) + 1
    const height = u24(firstAnmf, 9) + 1
    const flags = firstAnmf[15]
    if ((flags & 0xfc) !== 0) throw new Error('flags reservados del frame WebP no son válidos')
    if (canvasWidth < 1 || canvasHeight < 1 || width < 1 || height < 1 || x + width > canvasWidth || y + height > canvasHeight) {
        throw new Error('dimensiones o posición del primer frame WebP inválidas')
    }
    const maxDim = 8192
    const maxPixels = 16_777_216
    if ([canvasWidth, canvasHeight, width, height].some((n) => n > maxDim) || canvasWidth * canvasHeight > maxPixels || width * height > maxPixels) {
        throw new Error('dimensiones WebP superan el límite seguro de procesamiento')
    }

    const subchunks = []
    let hasImage = false
    let hasAlpha = false
    for (let pos = 16; pos < firstAnmf.length;) {
        if (firstAnmf.length - pos < 8) throw new Error('chunk interno ANMF incompleto')
        const type = firstAnmf.toString('ascii', pos, pos + 4)
        const size = u32(firstAnmf, pos + 4)
        const start = pos + 8
        const end = start + size
        if (end > firstAnmf.length) throw new Error(`chunk interno ${type} excede ANMF`)
        const payload = firstAnmf.subarray(start, end)
        if (type === 'ALPH') {
            if (hasAlpha || hasImage) throw new Error('orden o duplicación inválida de ALPH en ANMF')
            hasAlpha = true
        } else if (type === 'VP8 ') {
            if (hasImage) throw new Error('ANMF contiene más de un bitstream de imagen')
            hasImage = true
        } else if (type === 'VP8L') {
            if (hasImage || size < 5 || payload[0] !== 0x2f) throw new Error('bitstream VP8L del primer frame inválido')
            hasImage = true
            if ((payload[4] & 0x10) !== 0) hasAlpha = true
        } else {
            throw new Error(`chunk interno ANMF no compatible: ${type}`)
        }
        const next = end + (size & 1)
        if (next > firstAnmf.length) throw new Error('padding interno ANMF incompleto')
        subchunks.push(firstAnmf.subarray(pos, next))
        pos = next
    }
    if (!hasImage) throw new Error('el primer frame ANMF no contiene VP8 ni VP8L')

    const staticVp8x = Buffer.alloc(10)
    if (hasAlpha) staticVp8x[0] = 0x10
    putU24(staticVp8x, 4, width - 1)
    putU24(staticVp8x, 7, height - 1)
    const body = Buffer.concat([chunk('VP8X', staticVp8x), ...subchunks])
    const header = Buffer.alloc(12)
    header.write('RIFF', 0, 4, 'ascii')
    header.write('WEBP', 8, 4, 'ascii')
    const webp = Buffer.concat([header, body])
    webp.writeUInt32LE(webp.length - 8, 4)

    const bg = anim.subarray(0, 4)
    const background = `0x${bg[2].toString(16).padStart(2, '0')}${bg[1].toString(16).padStart(2, '0')}${bg[0].toString(16).padStart(2, '0')}@${(bg[3] / 255).toFixed(4)}`
    return { webp, canvasWidth, canvasHeight, x, y, width, height, background }
}

export function validateAnimatedSticker(data) {
    if (!Buffer.isBuffer(data) || data.length < 32 || data.length > 1 << 20) throw new Error('el sticker animado está vacío o supera 1 MiB')
    const frame = firstFrameAnimatedWebP(data)
    if (!frame) throw new Error('el archivo no es un WebP animado válido')
    return true
}

export function validateStaticSticker(data) {
    if (!Buffer.isBuffer(data) || data.length < 20 || data.length > 100 * 1024) throw new Error('el sticker está vacío o supera 100 KiB')
    if (data.toString('ascii', 0, 4) !== 'RIFF' || data.toString('ascii', 8, 12) !== 'WEBP' || u32(data, 4) + 8 !== data.length) {
        throw new Error('el sticker no es un contenedor RIFF/WEBP íntegro')
    }
    let imageChunks = 0
    let extended = false
    for (let pos = 12; pos < data.length;) {
        if (data.length - pos < 8) throw new Error('cabecera de chunk WebP incompleta')
        const type = data.toString('ascii', pos, pos + 4)
        const size = u32(data, pos + 4)
        const start = pos + 8
        const end = start + size
        if (end > data.length) throw new Error(`chunk WebP ${type} excede el archivo`)
        if (type === 'ANIM' || type === 'ANMF') throw new Error('el sticker generado debe ser estático')
        if (type === 'VP8 ' || type === 'VP8L') imageChunks++
        if (type === 'VP8X') {
            if (size !== 10 || extended) throw new Error('chunk VP8X inválido')
            extended = true
            if ((data[start] & 0x02) !== 0) throw new Error('el sticker WebP no puede estar marcado como animado')
        }
        pos = end + (size & 1)
        if (pos > data.length) throw new Error('padding de chunk WebP incompleto')
    }
    if (imageChunks !== 1) throw new Error('el sticker debe contener exactamente un bitstream de imagen')
    return true
}
