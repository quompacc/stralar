struct Globals {
    view: mat4x4<f32>,
    eye: vec4<f32>,
    // Fenster in Pixeln
    screen: vec4<f32>,
    bed: vec4<f32>,
    bed_line: vec4<f32>,
    bed_size: vec4<f32>,
}
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var video: texture_2d<f32>;
@group(0) @binding(4) var video_sampler: sampler;

fn shade(color: vec3<f32>, normal: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let n = normalize(normal);
    let to_eye = normalize(g.eye.xyz - world);
    let sun = normalize(vec3<f32>(-0.35, -0.65, 1.0));
    // Das Licht am Auge hält auch Unterseiten hell genug, um darauf zu malen
    let light = max(dot(n, sun), 0.0) * 0.50 + (0.5 + 0.5 * n.z) * 0.20 + max(dot(n, to_eye), 0.0) * 0.34 + 0.12;
    let rim = pow(1.0 - max(dot(n, to_eye), 0.0), 4.0) * 0.10;
    return color * light + vec3<f32>(rim);
}

struct Lit {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
}

@vertex
fn vs_mesh(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>,
           @location(2) offset: vec3<f32>, @location(3) color: vec4<f32>) -> Lit {
    var o: Lit;
    o.world = p + offset;
    o.pos = g.view * vec4<f32>(o.world, 1.0);
    o.normal = n;
    o.color = color;
    return o;
}

// Eine Bahn: ein Quader von a nach b, zu den Kanten hin gerundet schattiert
@vertex
fn vs_bead(@builtin(vertex_index) i: u32, @location(0) a: vec3<f32>, @location(1) b: vec3<f32>,
           @location(2) size: vec2<f32>, @location(3) color: vec4<f32>) -> Lit {
    var faces = array<vec3<f32>, 36>(
        vec3(0., -1., 1.), vec3(1., -1., 1.), vec3(1., 1., 1.), vec3(0., -1., 1.), vec3(1., 1., 1.), vec3(0., 1., 1.),
        vec3(0., -1., -1.), vec3(1., 1., -1.), vec3(1., -1., -1.), vec3(0., -1., -1.), vec3(0., 1., -1.), vec3(1., 1., -1.),
        vec3(0., 1., -1.), vec3(0., 1., 1.), vec3(1., 1., 1.), vec3(0., 1., -1.), vec3(1., 1., 1.), vec3(1., 1., -1.),
        vec3(0., -1., -1.), vec3(1., -1., 1.), vec3(0., -1., 1.), vec3(0., -1., -1.), vec3(1., -1., -1.), vec3(1., -1., 1.),
        vec3(0., -1., -1.), vec3(0., -1., 1.), vec3(0., 1., 1.), vec3(0., -1., -1.), vec3(0., 1., 1.), vec3(0., 1., -1.),
        vec3(1., -1., -1.), vec3(1., 1., 1.), vec3(1., -1., 1.), vec3(1., -1., -1.), vec3(1., 1., -1.), vec3(1., 1., 1.));
    let c = faces[i];
    var dir = b - a;
    let len = max(length(dir), 1e-5);
    dir = dir / len;
    var side = vec3<f32>(-dir.y, dir.x, 0.0);
    if (length(side) < 1e-4) { side = vec3<f32>(1.0, 0.0, 0.0); }
    side = normalize(side);
    let up = vec3<f32>(0.0, 0.0, 1.0);
    // Seiten schmaler als die Mitte: So trennen sich die Bahnen sichtbar
    let along = dir * (select(-0.5, 0.5, c.x > 0.5) * size.x * 0.8);
    let p = mix(a, b, c.x) + along + side * c.y * size.x * 0.5 + up * (c.z * 0.5 - 0.5) * size.y;
    var o: Lit;
    o.world = p;
    o.pos = g.view * vec4<f32>(p, 1.0);
    if (i < 12u) {
        o.normal = up * c.z + side * c.y * 0.55;
    } else if (i < 24u) {
        o.normal = side * c.y + up * c.z * 0.55;
    } else {
        o.normal = dir * (c.x * 2.0 - 1.0) + up * c.z * 0.3;
    }
    o.color = color;
    return o;
}

@fragment
fn fs_lit(i: Lit) -> @location(0) vec4<f32> {
    // Unter 1 leuchtet die Farbe von selbst, so bleibt Bemalung auch im Schatten deutlich
    let lit = shade(i.color.rgb, i.normal, i.world);
    return vec4<f32>(mix(i.color.rgb, lit, i.color.a), 1.0);
}

@vertex
fn vs_bed(@builtin(vertex_index) i: u32) -> Lit {
    var c = array<vec2<f32>, 6>(vec2(0., 0.), vec2(1., 0.), vec2(1., 1.), vec2(0., 0.), vec2(1., 1.), vec2(0., 1.));
    var o: Lit;
    o.world = vec3<f32>(c[i] * g.bed_size.xy, -0.02);
    o.pos = g.view * vec4<f32>(o.world, 1.0);
    o.normal = vec3<f32>(0., 0., 1.);
    return o;
}

fn grid(p: vec2<f32>, step: f32) -> f32 {
    let q = p / step;
    let w = max(fwidth(q), vec2<f32>(1e-5));
    let d = abs(q - round(q)) / w;
    let near = clamp(1.0 - min(d.x, d.y), 0.0, 1.0);
    // Zu eng stehende Linien ausblenden statt flimmern lassen
    return near * clamp(1.0 - max(w.x, w.y) * 2.5, 0.0, 1.0);
}

@fragment
fn fs_bed(i: Lit) -> @location(0) vec4<f32> {
    let p = i.world.xy;
    let line = max(grid(p, 10.0) * 0.55, grid(p, 50.0));
    let edge = min(min(p.x, p.y), min(g.bed_size.x - p.x, g.bed_size.y - p.y));
    let rim = clamp(1.6 - edge / max(fwidth(edge), 1e-5), 0.0, 1.0);
    let fade = 0.94 + 0.06 * (p.y / g.bed_size.y);
    return vec4<f32>(mix(g.bed.rgb * fade, g.bed_line.rgb, max(line, rim)), 1.0);
}

// ---- Oberfläche -----------------------------------------------------------
struct Quad {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) rect: vec4<f32>,
    @location(2) @interpolate(flat) clip: vec4<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) extra: vec4<f32>,
    @location(5) @interpolate(flat) params: vec4<f32>,
}

@vertex
fn vs_ui(@builtin(vertex_index) i: u32, @location(0) rect: vec4<f32>, @location(1) clip: vec4<f32>,
         @location(2) color: vec4<f32>, @location(3) extra: vec4<f32>, @location(4) params: vec4<f32>) -> Quad {
    var c = array<vec2<f32>, 6>(vec2(0., 0.), vec2(1., 0.), vec2(1., 1.), vec2(0., 0.), vec2(1., 1.), vec2(0., 1.));
    var grow = 1.0;
    if (params.x == 1.0) { grow = 0.0; }
    let p = rect.xy - grow + c[i] * (rect.zw + 2.0 * grow);
    var o: Quad;
    o.p = p;
    o.pos = vec4<f32>(p.x / g.screen.x * 2.0 - 1.0, 1.0 - p.y / g.screen.y * 2.0, 0.0, 1.0);
    o.rect = rect;
    o.clip = clip;
    o.color = color;
    o.extra = extra;
    o.params = params;
    return o;
}

@fragment
fn fs_ui(q: Quad) -> @location(0) vec4<f32> {
    var a = 0.0;
    let uv = q.extra.xy + (q.p - q.rect.xy) / max(q.rect.zw, vec2<f32>(1e-5)) * (q.extra.zw - q.extra.xy);
    var color = q.color.rgb;
    let glyph = textureSampleLevel(atlas, atlas_sampler, uv, 0.0).r;
    if (q.params.x == 1.0) {
        a = glyph;
    } else if (q.params.x == 3.0) {
        // Weicher Schatten: läuft innerhalb der Fläche nach außen aus
        let half = q.rect.zw * 0.5;
        let d2 = abs(q.p - q.rect.xy - half) - half + q.params.y;
        let d = length(max(d2, vec2<f32>(0.0))) + min(max(d2.x, d2.y), 0.0) - q.params.y;
        a = clamp(-d / q.params.y, 0.0, 1.0);
        a = a * a;
    } else if (q.params.x == 2.0) {
        // Strich mit runden Enden
        let pa = q.p - q.extra.xy;
        let ba = q.extra.zw - q.extra.xy;
        let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
        a = clamp(q.params.y - length(pa - ba * h) + 0.5, 0.0, 1.0);
    } else {
        let half = q.rect.zw * 0.5;
        let r = min(q.params.y, min(half.x, half.y));
        let d2 = abs(q.p - q.rect.xy - half) - half + r;
        let d = length(max(d2, vec2<f32>(0.0))) + min(max(d2.x, d2.y), 0.0) - r;
        a = clamp(0.5 - d, 0.0, 1.0);
        // Statt einer Farbe das Kamerabild
        if (q.params.x == 4.0) { color = textureSampleLevel(video, video_sampler, uv, 0.0).rgb; }
        if (q.params.z > 0.0) { a = a * clamp(0.5 + d + q.params.z, 0.0, 1.0); }
    }
    if (q.p.x < q.clip.x || q.p.y < q.clip.y || q.p.x > q.clip.x + q.clip.z || q.p.y > q.clip.y + q.clip.w) { a = 0.0; }
    return vec4<f32>(color, q.color.a * a);
}
