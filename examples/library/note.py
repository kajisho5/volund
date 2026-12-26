"""A note in a room, in Python. In a folder where you ran `volund library`:

    python note.py build/library/linux/libvolund.so

It writes note.wav. The programs in the other languages here write the same file, down to the bit.
Nothing has to be installed. With an array of NumPy, pass array.ctypes.data in place of the addresses below."""

import ctypes
import struct
import sys
from ctypes import POINTER, c_bool, c_double, c_float, c_uint32, c_void_p


class Setup(ctypes.Structure):
    _fields_ = [("rate", c_double), ("channels", c_uint32), ("offline", c_bool), ("live", c_bool)]


volund = ctypes.CDLL(sys.argv[1])
FLOATS = POINTER(c_float)


def function(name, *kinds, gives=None):
    """ctypes has to be told what a function takes and gives"""
    it = getattr(volund, "volund_" + name)
    it.argtypes, it.restype = kinds, gives
    return it


free = function("free", c_void_p)
osc_new = function("osc_new", c_float, gives=c_void_p)
osc_saw = function("osc_saw", c_void_p, c_float, FLOATS, c_uint32)
envelope_new = function("envelope_new", POINTER(Setup), gives=c_void_p)
envelope_set = function("envelope_set", c_void_p, c_float, c_float, c_float, c_float)
envelope_start = function("envelope_start", c_void_p)
envelope_release = function("envelope_release", c_void_p)
envelope_run = function("envelope_run", c_void_p, FLOATS, c_uint32)
ladder_new = function("ladder_new", POINTER(Setup), gives=c_void_p)
ladder_set = function("ladder_set", c_void_p, c_float, c_float)
ladder_run = function("ladder_run", c_void_p, POINTER(FLOATS), POINTER(FLOATS), c_uint32)
reverb_new = function("reverb_new", POINTER(Setup), gives=c_void_p)
reverb_set = function("reverb_set", c_void_p, c_float, c_float, c_float)
reverb_run = function("reverb_run", c_void_p, POINTER(FLOATS), POINTER(FLOATS), c_uint32)

RATE, FRAMES = 48000, 480
setup = Setup(rate=RATE, channels=2, offline=True, live=False)
parts = wave, shape, cut, room = osc_new(0.0), envelope_new(setup), ladder_new(setup), reverb_new(setup)
if None in parts:
    sys.exit("not enough memory")
envelope_set(shape, 2.0, 300.0, 0.4, 500.0)
ladder_set(cut, 1800.0, 0.3)
reverb_set(room, 1.8, 1.0, 0.5)
envelope_start(shape)  # the key goes down

row = c_float * FRAMES
note, level, left, right, wet_left, wet_right = (row() for _ in range(6))
address = lambda row: ctypes.cast(row, FLOATS)
dry = (FLOATS * 2)(address(left), address(right))
wet = (FLOATS * 2)(address(wet_left), address(wet_right))
sound = []
for block in range(200):
    if block == 50:
        envelope_release(shape)  # half a second later, the key comes up
    osc_saw(wave, 110.0 / RATE, note, FRAMES)
    envelope_run(shape, level, FRAMES)
    for i in range(FRAMES):
        left[i] = right[i] = note[i] * level[i]
    ladder_run(cut, dry, dry, FRAMES)
    reverb_run(room, dry, wet, FRAMES)
    for i in range(FRAMES):
        sound += [left[i] + 0.25 * wet_left[i], right[i] + 0.25 * wet_right[i]]
for part in parts:
    free(part)

data = struct.pack(f"<{len(sound)}f", *sound)
with open("note.wav", "wb") as file:
    # 32-bit floating point, stereo
    file.write(struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", 36 + len(data), b"WAVE", b"fmt ", 16, 3, 2, RATE, RATE * 8, 8, 32, b"data", len(data)))
    file.write(data)
