struct Frame {
    // World to clip space for positions relative to the opened folder.
    matrix: mat4x4<f32>,
    colors: array<vec4<f32>, 8>,
    // Size of the canvas in pixels.
    canvas: vec2<f32>,
    // Radius in pixels of a point of radius 1 at depth 1.
    point_scale: f32,
    // Seconds since the animation started.
    time: f32,
    duration: f32,
    // Size of one logical pixel.
    pixel: f32,
    // File type to emphasize, or 8 for all.
    highlight: u32,
    padding: u32,
};

@group(0) @binding(0) var<uniform> frame: Frame;

fn progress(delay: f32) -> f32 {
    return clamp((frame.time - delay) / frame.duration, 0.0, 1.0);
}

fn ease(t: f32) -> f32 {
    return t * t * (3.0 - 2.0 * t);
}

// How much of the initial speed is still felt, in seconds.
fn carry(t: f32) -> f32 {
    return t * (1.0 - t) * (1.0 - t) * frame.duration;
}

struct PointIn {
    @location(0) from_pos: vec3<f32>,
    @location(1) from_radius: f32,
    @location(2) to_pos: vec3<f32>,
    @location(3) to_radius: f32,
    @location(4) delay: f32,
    @location(5) seed: f32,
    @location(6) file_type: u32,
    @location(7) dimmed: u32,
    @location(8) velocity: vec3<f32>,
};

struct PointOut {
    @builtin(position) position: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) @interpolate(flat) color: vec3<f32>,
};

// Must match Animation::local_point.
@vertex
fn point_vertex(@builtin(vertex_index) vertex: u32, p: PointIn) -> PointOut {
    let t = progress(p.delay);
    let wave = sin(3.14159265 * t);
    let bend = wave * wave * 0.13 * distance(p.from_pos, p.to_pos);
    let direction = vec3(sin(p.seed * 6.0), cos(p.seed * 17.0), sin(p.seed * 31.0));
    let center = mix(p.from_pos, p.to_pos, ease(t)) + direction * bend + p.velocity * carry(t);
    let radius = mix(p.from_radius, p.to_radius, ease(t));

    var out: PointOut;
    var clip = frame.matrix * vec4(center, 1.0);
    if radius <= 0.0 || clip.w <= 0.0 {
        out.position = vec4(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    let pixels = clamp(radius * frame.point_scale / clip.w, 0.85 * frame.pixel, 17.0 * frame.pixel);
    let corner = vec2(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
    out.position = clip + vec4(corner * pixels * 2.0 / frame.canvas * clip.w, 0.0, 0.0);
    out.corner = corner;
    let faded = p.dimmed != 0u || (frame.highlight < 8u && frame.highlight != p.file_type);
    out.color = frame.colors[p.file_type].rgb * select(1.0, 0.22, faded);
    return out;
}

@fragment
fn point_fragment(in: PointOut) -> @location(0) vec4<f32> {
    let r = dot(in.corner, in.corner);
    if r > 1.0 {
        discard;
    }
    // Light from the upper left makes discs look like balls.
    let light = 0.86 + 0.24 * (in.corner.y * 0.6 - in.corner.x * 0.4) * (1.0 - r * 0.3);
    return vec4(in.color * light, 1.0);
}

struct BoxIn {
    @location(0) from_center: vec3<f32>,
    @location(1) from_brightness: f32,
    @location(2) to_center: vec3<f32>,
    @location(3) to_brightness: f32,
    @location(4) from_half: vec3<f32>,
    @location(5) to_half: vec3<f32>,
    @location(6) center_velocity: vec3<f32>,
    @location(7) half_velocity: vec3<f32>,
};

struct BoxOut {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) brightness: f32,
};

// Draws the 12 edges of a cube from 24 vertices, without a vertex buffer.
@vertex
fn box_vertex(@builtin(vertex_index) vertex: u32, b: BoxIn) -> BoxOut {
    let edge = vertex / 2u;
    let axis = edge / 4u;
    let first = f32(edge & 1u) * 2.0 - 1.0;
    let second = f32((edge >> 1u) & 1u) * 2.0 - 1.0;
    let along = f32(vertex & 1u) * 2.0 - 1.0;
    var corner = vec3(along, first, second);
    if axis == 1u {
        corner = vec3(second, along, first);
    } else if axis == 2u {
        corner = vec3(first, second, along);
    }
    let t = progress(0.0);
    let center = mix(b.from_center, b.to_center, ease(t)) + b.center_velocity * carry(t);
    let half = mix(b.from_half, b.to_half, ease(t)) + b.half_velocity * carry(t);
    var out: BoxOut;
    out.position = frame.matrix * vec4(center + corner * half, 1.0);
    out.brightness = mix(b.from_brightness, b.to_brightness, ease(t));
    return out;
}

@fragment
fn box_fragment(in: BoxOut) -> @location(0) vec4<f32> {
    return vec4(vec3(0.6 * in.brightness), in.brightness);
}
