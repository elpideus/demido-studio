/* From Telegram Web A (github.com/Ajaxy/telegram-tt, GPL-3.0-or-later), src/util/encoding/buffer.ts at commit
   ebbfd41: only what the call code uses, unchanged (DECISIONS G49). */
export function concat(...buffers: Uint8Array[]): Uint8Array<ArrayBuffer> {
  const totalLength = buffers.reduce((acc, buffer) => acc + buffer.length, 0)
  const result = new Uint8Array(totalLength)
  let offset = 0
  for (const buffer of buffers) {
    result.set(buffer, offset)
    offset += buffer.length
  }
  return result
}

export function copy(buffer: Uint8Array): Uint8Array {
  return new Uint8Array(buffer)
}

export function buffersEqual(buffer1: Uint8Array, buffer2: Uint8Array): boolean {
  if (buffer1.length !== buffer2.length) return false
  for (let i = 0; i < buffer1.length; i++) {
    if (buffer1[i] !== buffer2[i]) return false
  }
  return true
}

export function compareBuffersConstantTime(buffer1: Uint8Array, buffer2: Uint8Array): boolean {
  if (buffer1.length !== buffer2.length) return false
  let difference = 0
  for (let byteIndex = 0; byteIndex < buffer1.length; byteIndex++) {
    difference |= buffer1[byteIndex] ^ buffer2[byteIndex]
  }
  return difference === 0
}

export function readUint32LE(buffer: Uint8Array, offset = 0) {
  checkBounds(buffer, offset, 4)
  return (buffer[offset] | (buffer[offset + 1] << 8) | (buffer[offset + 2] << 16)) + buffer[offset + 3] * 0x1000000
}

export function readUint32BE(buffer: Uint8Array, offset = 0) {
  checkBounds(buffer, offset, 4)
  return buffer[offset] * 0x1000000 + ((buffer[offset + 1] << 16) | (buffer[offset + 2] << 8) | buffer[offset + 3])
}

export function writeUint32LE(buffer: Uint8Array, value: number, offset = 0) {
  checkBounds(buffer, offset, 4)
  buffer[offset] = value & 0xFF
  buffer[offset + 1] = value >>> 8
  buffer[offset + 2] = value >>> 16
  buffer[offset + 3] = value >>> 24
}

export function writeUint32BE(buffer: Uint8Array, value: number, offset = 0) {
  checkBounds(buffer, offset, 4)
  buffer[offset] = value >>> 24
  buffer[offset + 1] = value >>> 16
  buffer[offset + 2] = value >>> 8
  buffer[offset + 3] = value & 0xFF
}

export function readBigUint64LE(buffer: Uint8Array, offset = 0) {
  checkBounds(buffer, offset, 8)
  const low = buffer[offset] + buffer[offset + 1] * 0x100 + buffer[offset + 2] * 0x10000 + buffer[offset + 3] * 0x1000000
  const high = buffer[offset + 4] + buffer[offset + 5] * 0x100 + buffer[offset + 6] * 0x10000 + buffer[offset + 7] * 0x1000000
  return BigInt(low) + (BigInt(high) << 32n)
}

export function readBigUint64BE(buffer: Uint8Array, offset = 0) {
  checkBounds(buffer, offset, 8)
  const high = buffer[offset] * 0x1000000 + buffer[offset + 1] * 0x10000 + buffer[offset + 2] * 0x100 + buffer[offset + 3]
  const low = buffer[offset + 4] * 0x1000000 + buffer[offset + 5] * 0x10000 + buffer[offset + 6] * 0x100 + buffer[offset + 7]
  return BigInt(low) + (BigInt(high) << 32n)
}

export function bufferFromHex(hex: string): Uint8Array<ArrayBuffer> {
  const bytes = new Uint8Array(hex.length / 2)
  for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16)
  return bytes
}

const textEncoder = new TextEncoder()
const textDecoder = new TextDecoder()

export function bufferFromUtf8(value: string): Uint8Array<ArrayBuffer> {
  return textEncoder.encode(value)
}

export function bufferToUtf8(bytes: Uint8Array): string {
  return textDecoder.decode(bytes)
}

function checkBounds(buffer: Uint8Array, offset: number, byteLength: number) {
  if (!Number.isInteger(offset) || offset < 0 || offset + byteLength > buffer.length) {
    throw new RangeError('Offset is outside the bounds of the buffer')
  }
}
