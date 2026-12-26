// A note in a room, in Swift. In a folder where you ran `volund library`:
//
//   swiftc note.swift -import-objc-header build/library/volund.h build/library/macos/libvolund.a -o note && ./note
//
// It writes note.wav. The programs in the other languages here write the same file, down to the bit
import Foundation

let rate: UInt32 = 48000, frames = 480
var setup = volund_setup(rate: Double(rate), channels: 2, offline: true, live: false)
guard let wave = volund_osc_new(0), let shape = volund_envelope_new(&setup), let cut = volund_ladder_new(&setup), let room = volund_reverb_new(&setup) else {
    fatalError("not enough memory")
}
volund_envelope_set(shape, 2, 300, 0.4, 500)
volund_ladder_set(cut, 1800, 0.3)
volund_reverb_set(room, 1.8, 1, 0.5)
volund_envelope_start(shape) // the key goes down

// rows that stay where they are, as the functions want them
func row() -> UnsafeMutablePointer<Float> {
    let row = UnsafeMutablePointer<Float>.allocate(capacity: frames)
    row.initialize(repeating: 0, count: frames)
    return row
}
let note = row(), level = row(), left = row(), right = row(), wetLeft = row(), wetRight = row()
let dry: [UnsafePointer<Float>?] = [UnsafePointer(left), UnsafePointer(right)]
let dryOut: [UnsafeMutablePointer<Float>?] = [left, right]
let wet: [UnsafeMutablePointer<Float>?] = [wetLeft, wetRight]
var sound: [Float] = []
for block in 0..<200 {
    if block == 50 { volund_envelope_release(shape) } // half a second later, the key comes up
    volund_osc_saw(wave, 110 / Float(rate), note, UInt32(frames))
    volund_envelope_run(shape, level, UInt32(frames))
    for i in 0..<frames {
        left[i] = note[i] * level[i]
        right[i] = left[i]
    }
    volund_ladder_run(cut, dry, dryOut, UInt32(frames))
    volund_reverb_run(room, dry, wet, UInt32(frames))
    for i in 0..<frames {
        sound.append(left[i] + 0.25 * wetLeft[i])
        sound.append(right[i] + 0.25 * wetRight[i])
    }
}
for part in [wave, shape, cut, room] { volund_free(UnsafeMutableRawPointer(part)) }
for row in [note, level, left, right, wetLeft, wetRight] { row.deallocate() }

var file = Data()
func number<T: FixedWidthInteger>(_ value: T) { withUnsafeBytes(of: value.littleEndian) { file.append(contentsOf: $0) } }
let size = UInt32(sound.count * 4)
file.append(contentsOf: "RIFF".utf8); number(36 + size); file.append(contentsOf: "WAVEfmt ".utf8); number(UInt32(16))
number(UInt16(3)); number(UInt16(2)); number(rate); number(rate * 8); number(UInt16(8)); number(UInt16(32)) // 32-bit floating point, stereo
file.append(contentsOf: "data".utf8); number(size)
for sample in sound { number(sample.bitPattern) }
try file.write(to: URL(fileURLWithPath: "note.wav"))
