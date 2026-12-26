//! {{入力を押し込んで歪ませ、高い音を丸める。Mix・Output・Bypass は共通の枠が受け持つ|Pushes the input into distortion and rounds off the highs. The frame takes care of Mix, Output and Bypass}}

const v = @import("volund"); // build/core.h

// {{C の関数。計算の関数は VOLUND のもので、どの OS でも同じ音になる（std.math のものは、少し違う）|Functions of C. The math functions are those of VOLUND, which sound the same on every OS (those of std.math differ a little)}}
extern fn calloc(usize, usize) ?*anyopaque;
extern fn free(?*anyopaque) void;
extern fn expf(f32) f32;
extern fn tanhf(f32) f32;

const Core = struct {
    a: f32,
    z: [2]f32,
};

fn own(it: ?*v.core) *Core {
    return @ptrCast(@alignCast(it.?));
}
fn create() callconv(.c) ?*v.core {
    return @ptrCast(calloc(1, @sizeOf(Core)));
}
fn destroy(it: ?*v.core) callconv(.c) void {
    free(it);
}
fn reset(it: ?*v.core) callconv(.c) void {
    own(it).z = .{ 0, 0 };
}

/// {{32 サンプルに 1 回。係数はここで計算する|Once every 32 samples. Coefficients are computed here}}
fn control(it: ?*v.core, p: [*c]const v.core_params, cx: [*c]const v.volund_context) callconv(.c) void {
    own(it).a = 1 - expf(-6.2831853 * p.*.tone.now / cx.*.rate);
}

fn process(it: ?*v.core, p: [*c]const v.core_params, b: [*c]const v.volund_block) callconv(.c) void {
    const core = own(it);
    const hard = p.*.shape.step == v.SHAPE_HARD;
    for (0..b.*.channels) |c| {
        for (0..b.*.frames) |i| {
            const x = b.*.input[c][i] * p.*.drive.gain[i];
            const bent = if (hard) @min(@max(x, -1), 1) else tanhf(x);
            core.z[c] += core.a * (bent - core.z[c]);
            b.*.output[c][i] = core.z[c];
        }
    }
}

const table: v.volund_core = .{
    .header = v.VOLUND_HEADER,
    .create = create,
    .destroy = destroy,
    .reset = reset,
    .control = control,
    .process = process,
};
export fn volund_core_entry() callconv(.c) *const v.volund_core {
    return &table;
}
