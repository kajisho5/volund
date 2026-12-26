// A note in a room, in C++. In a folder where you ran `volund library`:
//
//   c++ -std=c++17 -I build/library note.cpp build/library/linux/libvolund.a -o note && ./note
//
// It writes note.wav. The programs in the other languages here write the same file, down to the bit
#include "volund.h"
#include <fstream>
#include <memory>
#include <vector>

// gives the memory back by itself
struct Free {
    void operator()(void *part) const { volund_free(part); }
};
template <class T> using Part = std::unique_ptr<T, Free>;

static void write_wav(const char *name, const std::vector<float> &sound, uint32_t rate) {
    std::ofstream file(name, std::ios::binary);
    auto text = [&](const char *four) { file.write(four, 4); };
    auto number = [&](uint32_t value, int bytes) { file.write(reinterpret_cast<const char *>(&value), bytes); };
    const uint32_t size = static_cast<uint32_t>(sound.size() * 4);
    text("RIFF"), number(36 + size, 4), text("WAVE"), text("fmt "), number(16, 4);
    number(3, 2), number(2, 2), number(rate, 4), number(rate * 8, 4), number(8, 2), number(32, 2); // 32-bit floating point, stereo
    text("data"), number(size, 4);
    file.write(reinterpret_cast<const char *>(sound.data()), size);
}

int main() {
    const volund_setup setup = {48000.0, 2, true, false};
    Part<volund_osc> wave(volund_osc_new(0.0f));
    Part<volund_envelope> shape(volund_envelope_new(&setup));
    Part<volund_ladder> cut(volund_ladder_new(&setup));
    Part<volund_reverb> room(volund_reverb_new(&setup));
    if (!wave || !shape || !cut || !room) return 1; // not enough memory
    volund_envelope_set(shape.get(), 2.0f, 300.0f, 0.4f, 500.0f);
    volund_ladder_set(cut.get(), 1800.0f, 0.3f);
    volund_reverb_set(room.get(), 1.8f, 1.0f, 0.5f);
    volund_envelope_start(shape.get()); // the key goes down

    const uint32_t frames = 480;
    std::vector<float> note(frames), level(frames), left(frames), right(frames), wet_left(frames), wet_right(frames), sound;
    float *dry[] = {left.data(), right.data()}, *wet[] = {wet_left.data(), wet_right.data()};
    for (int block = 0; block < 200; block++) {
        if (block == 50) volund_envelope_release(shape.get()); // half a second later, the key comes up
        volund_osc_saw(wave.get(), 110.0f / 48000.0f, note.data(), frames);
        volund_envelope_run(shape.get(), level.data(), frames);
        for (uint32_t i = 0; i < frames; i++) left[i] = right[i] = note[i] * level[i];
        volund_ladder_run(cut.get(), dry, dry, frames);
        volund_reverb_run(room.get(), dry, wet, frames);
        for (uint32_t i = 0; i < frames; i++) {
            sound.push_back(left[i] + 0.25f * wet_left[i]);
            sound.push_back(right[i] + 0.25f * wet_right[i]);
        }
    }
    write_wav("note.wav", sound, 48000);
}
