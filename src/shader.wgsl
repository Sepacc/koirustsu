struct SceneUniform {
    view_proj: mat4x4<f32>,
    light_dir: vec4<f32>,     // xyz = normalized dir toward light, w = outline_width
    camera_pos: vec4<f32>,    // xyz = camera world pos, w = shadow_density (0..1)
    outline_color: vec4<f32>, // rgb = outline color, w = rim_strength
    ramp_params: vec4<f32>,   // x = shadow_type (0..6), y = outline_density (0..1), z = time, w = unused
};

struct MaterialUniform {
    base_color: vec4<f32>,   // linear RGB + alpha
    color2: vec4<f32>,       // linear RGB + alpha (cheek on face / start on hair)
    color3: vec4<f32>,       // linear RGB + alpha (eyeshadow on face / end on hair)
    color4: vec4<f32>,       // linear RGB + alpha (lip on face)
    shadow_color: vec4<f32>, // linear RGB + alpha
    // x = kind (0=cloth/std, 1=skin, 2=hair, 3=eye_iris, 4=unlit/overlay, 5=floor, 6=eye_white, 7=emblem, 8=glass)
    // y = has_main_tex (0 or 1), z = has_mask_tex (0 or 1), w = gloss_power
    params: vec4<f32>,
    // x = has_detail_tex (0 or 1), y = alpha_mask_chan / has_eyeshadow / has_hairgloss, z = has_overlay, w = has_pat3
    extra: vec4<f32>,
    // _HairGloss_ST for hair (xy = scale, zw = offset)
    extra2: vec4<f32>,
    pat_color1: vec4<f32>,
    pat_color2: vec4<f32>,
    pat_color3: vec4<f32>,
    pat_uv12: vec4<f32>,     // xy = pat1 repeat, zw = pat2 repeat (or kind=10: center, scale)
    pat_uv3: vec4<f32>,      // xy = pat3 repeat, z = has_pat1, w = has_pat2 (or kind=10: cos/sin, has_mask, clamp)
    surf_params: vec4<f32>,  // x = metallic, y = smoothness, z = emissive_pow, w = another_ramp_blend
    surf_params2: vec4<f32>, // x = ramp_or_mg_mode, y = line_or_em_mode, z = detail_r_disable, w = bump_scale
    surf_color: vec4<f32>,   // rgb = emissive color, w = another_ramp_full
};

@group(0) @binding(0)
var<uniform> scene: SceneUniform;
@group(0) @binding(1)
var t_ramps: texture_2d<f32>;
@group(0) @binding(2)
var s_ramp: sampler;
@group(0) @binding(3)
var t_lut: texture_3d<f32>;
@group(0) @binding(4)
var s_lut: sampler;

@group(1) @binding(0)
var<uniform> mat: MaterialUniform;
@group(1) @binding(1)
var t_main: texture_2d<f32>;
@group(1) @binding(2)
var t_mask: texture_2d<f32>;
@group(1) @binding(3)
var t_detail: texture_2d<f32>;
@group(1) @binding(4)
var t_alpha_mask: texture_2d<f32>;
@group(1) @binding(5)
var s_tex: sampler;
@group(1) @binding(6)
var t_overlay: texture_2d<f32>;
@group(1) @binding(7)
var t_pat1: texture_2d<f32>;
@group(1) @binding(8)
var t_pat2: texture_2d<f32>;
@group(1) @binding(9)
var t_pat3: texture_2d<f32>;
@group(1) @binding(10)
var t_another_ramp: texture_2d<f32>;
@group(1) @binding(11)
var t_line_mask: texture_2d<f32>;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv2: vec2<f32>,
    @location(4) uv1: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv2: vec2<f32>,
    @location(4) uv1: vec2<f32>,
};

fn safe_normalize(v: vec3<f32>) -> vec3<f32> {
    let l2 = dot(v, v);
    return select(vec3<f32>(0.0, 1.0, 0.0), v * inverseSqrt(l2), l2 > 1e-12);
}

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.world_pos = in.position;
    out.world_normal = safe_normalize(in.normal);
    out.uv = in.uv;
    out.uv2 = in.uv2;
    out.uv1 = in.uv1;
    out.clip_pos = scene.view_proj * vec4<f32>(in.position, 1.0);
    return out;
}

@vertex
fn vs_outline(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    let n = safe_normalize(in.normal);
    let dist = length(scene.camera_pos.xyz - in.position);
    let width = scene.light_dir.w * clamp(dist * 0.55, 0.30, 1.4);
    let extruded = in.position + n * width;
    out.world_pos = extruded;
    out.world_normal = n;
    out.uv = in.uv;
    out.uv2 = in.uv2;
    out.uv1 = in.uv1;
    out.clip_pos = scene.view_proj * vec4<f32>(extruded, 1.0);
    return out;
}

fn lin_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = max(c, vec3<f32>(0.0)) * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(1e-5)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn srgb_to_lin(c: vec3<f32>) -> vec3<f32> {
    let lo = max(c, vec3<f32>(0.0)) / 12.92;
    let hi = pow((max(c, vec3<f32>(1e-5)) + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn apply_lut(lit: vec3<f32>) -> vec3<f32> {
    let srgb = clamp(lin_to_srgb(lit), vec3<f32>(0.0), vec3<f32>(1.0));
    let lut_uv = srgb * (31.0 / 32.0) + vec3<f32>(0.5 / 32.0);
    return srgb_to_lin(textureSampleLevel(t_lut, s_lut, lut_uv, 0.0).rgb);
}

fn overlay_c(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    let lo = 2.0 * a * b;
    let hi = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - a) * (vec3<f32>(1.0) - b);
    return select(lo, hi, a > vec3<f32>(0.5));
}

@fragment
fn fs_outline(in: VertexOut) -> @location(0) vec4<f32> {
    if (mat.params.x >= 2.5 || scene.ramp_params.y < 0.01) {
        discard;
    }
    if (mat.params.x < 0.5 && mat.extra.y > 0.5) {
        let am = textureSample(t_alpha_mask, s_tex, in.uv);
        let keep = select(
            select(am.r, am.g, mat.extra.y > 1.5),
            select(am.r, am.r * am.a, am.a < 0.99),
            mat.extra.y > 2.5
        );
        if (keep < 0.5) {
            discard;
        }
    }
    if (mat.params.y > 0.5) {
        let tex = textureSample(t_main, s_tex, in.uv);
        let outline_cut = select(0.25, 0.5, mat.params.x < 0.5);
        if (tex.a < outline_cut) {
            discard;
        }
        // Do not extrude dark outline inward over the face mouth interior cavity
        if (mat.params.x > 0.5 && mat.params.x < 1.5 && mat.extra2.z < 1.5 && tex.r < 0.35) {
            discard;
        }
    }
    let mat_tint = mat.base_color.rgb * 0.20;
    let col = mix(mat.base_color.rgb * 0.45, mix(mat_tint, scene.outline_color.rgb, 0.30), scene.ramp_params.y);
    return vec4<f32>(col, 1.0);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let kind = i32(mat.params.x + 0.5);

    if (kind == 5) {
        let r = length(in.uv - vec2<f32>(0.5, 0.5)) * 2.0;
        let alpha = smoothstep(1.0, 0.15, r) * 0.26;
        if (alpha < 0.01) {
            discard;
        }
        return vec4<f32>(0.02, 0.02, 0.04, alpha);
    }

    if (kind == 0 && mat.extra.y > 0.5) {
        let am = textureSample(t_alpha_mask, s_tex, in.uv);
        let keep = select(
            select(am.r, am.g, mat.extra.y > 1.5),
            select(am.r, am.r * am.a, am.a < 0.99),
            mat.extra.y > 2.5
        );
        if (keep < 0.5) {
            discard;
        }
    }

    if (kind == 10) {
        // Skin overlay: body/face tattoos, moles, sunburn, underhair mapped via affine Unity UV
        let uv_u = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
        let center = mat.pat_uv12.xy;
        let sc = mat.pat_uv12.zw;
        let cs = mat.pat_uv3.xy;
        let rel = uv_u - center;
        let rot_rel = vec2<f32>(rel.x * cs.x - rel.y * cs.y, rel.x * cs.y + rel.y * cs.x);
        let t_u = rot_rel * sc + vec2<f32>(0.5, 0.5);
        let in_box = select(
            1.0,
            step(0.002, t_u.x) * step(t_u.x, 0.998) * step(0.002, t_u.y) * step(t_u.y, 0.998),
            mat.pat_uv3.w > 0.5
        );
        let t_uv = vec2<f32>(t_u.x, 1.0 - t_u.y);
        let ptex = textureSample(t_main, s_tex, clamp(t_uv, vec2<f32>(0.0), vec2<f32>(1.0)));
        var pmask = 1.0;
        if (mat.pat_uv3.z > 0.5) {
            pmask = textureSample(t_alpha_mask, s_tex, in.uv).r;
        }
        let alpha_src = select(ptex.a, ptex.r, mat.extra2.y > 0.5);
        let alpha = alpha_src * mat.base_color.a * in_box * pmask;
        if (alpha < 0.015) {
            discard;
        }
        let albedo_t = select(ptex.rgb * mat.base_color.rgb, mat.base_color.rgb, mat.extra2.y > 0.5);
        let l_t = normalize(scene.light_dir.xyz);
        let ramp_u_t = clamp(dot(normalize(in.world_normal), l_t) * 0.5 + 0.5, 0.01, 0.99);
        let ramp_v_t = (scene.ramp_params.x + 0.5) / 7.0;
        let rval_t = textureSample(t_ramps, s_ramp, vec2<f32>(ramp_u_t, ramp_v_t)).r;
        let shadow_density_t = scene.camera_pos.w;
        let shad_tint_t = mix(vec3<f32>(1.0), mat.shadow_color.rgb, 0.55) * vec3<f32>(0.88, 0.84, 0.86);
        let shad_col_t = mix(albedo_t, albedo_t * shad_tint_t, shadow_density_t);
        let lit_t = mix(shad_col_t, albedo_t, rval_t);
        return vec4<f32>(apply_lut(lit_t), alpha);
    }

    if (kind == 6) {
        var wt = vec4<f32>(1.0);
        if (mat.params.y > 0.5) {
            wt = textureSample(t_main, s_tex, in.uv);
        }
        if (wt.a < 0.08) {
            discard;
        }
        // t_main is uploaded as Rgba8UnormSrgb; decode mask & colors to sRGB to match Koikatsu create_eye_white blend
        let mask = lin_to_srgb(wt.rgb).r;
        let col_srgb = mix(lin_to_srgb(mat.color2.rgb), lin_to_srgb(mat.base_color.rgb), mask);
        let col = srgb_to_lin(col_srgb);
        return vec4<f32>(apply_lut(col), wt.a * mat.base_color.a);
    }

    if (kind == 3) {
        var iris_uv = in.uv;
        var in_iris = 1.0;
        if (mat.pat_color2.y > 0.5) {
            // Exact Koikatsu ChaControl + EyeLookMaterialControll UV transform:
            // scale = lerp(1.8, -0.2, pupilSize); texScale = 1 + scale;
            // offset.x = lerp(0.2, -0.6, pupilX) * (L: +1, R: -1);
            // offset.y = lerp(-0.5, 0.5, pupilY);
            let eye_side = select(-1.0, 1.0, mat.pat_color2.x > 0.0);
            let center = vec2<f32>(0.5, 0.5);
            let pw = clamp(mat.pat_color1.x, -1.0, 2.0);
            let ph = clamp(mat.pat_color1.y, -1.0, 2.0);
            let px = clamp(mat.pat_color1.z, -1.0, 2.0);
            let py = clamp(mat.pat_color1.w, -1.0, 2.0);
            let sc_x = mix(1.8, -0.2, pw);
            let sc_y = mix(1.8, -0.2, ph);
            let tex_scale = max(vec2<f32>(1.0 + sc_x, 1.0 + sc_y), vec2<f32>(0.25));
            let off_x = mix(0.2, -0.6, px) * eye_side;
            let off_y = mix(-0.5, 0.5, py);
            let mult_x = mix(1.0, 5.0, clamp(sc_x, 0.0, 1.0));
            let mult_y = mix(1.0, 5.0, clamp(sc_y, 0.0, 1.0));
            let uv_off = vec2<f32>(off_x * 0.1 * mult_x, off_y * 0.1 * mult_y);
            iris_uv = (in.uv - center) * tex_scale + center + uv_off;
            in_iris = step(0.01, iris_uv.x) * step(iris_uv.x, 0.99) * step(0.01, iris_uv.y) * step(iris_uv.y, 0.99);
            iris_uv = clamp(iris_uv, vec2<f32>(0.0), vec2<f32>(1.0));
        }
        var iris_tex = vec4<f32>(1.0);
        if (mat.params.y > 0.5) {
            iris_tex = textureSample(t_main, s_tex, iris_uv);
        }
        var ksox_under = vec4<f32>(0.0);
        if (mat.surf_params2.x > 0.5) {
            ksox_under = textureSample(t_another_ramp, s_tex, iris_uv);
        }
        var ksox_over = vec4<f32>(0.0);
        if (mat.surf_params2.y > 0.5) {
            ksox_over = textureSample(t_line_mask, s_tex, iris_uv);
        }
        let max_a = max(iris_tex.a * in_iris, max(ksox_under.a, ksox_over.a));
        if (max_a < 0.06) {
            discard;
        }
        var grad_t = clamp((iris_uv.y - 0.18) / 0.64, 0.0, 1.0);
        if (mat.extra.x > 0.5) {
            let g_scale = max(mat.extra2.z + 0.35, 0.25);
            let g_off = (mat.extra2.y - 0.5) * 0.6;
            let g_uv = vec2<f32>(iris_uv.x, clamp((iris_uv.y - 0.5) / g_scale + 0.5 - g_off, 0.0, 1.0));
            grad_t = textureSample(t_detail, s_tex, g_uv).r;
        }
        // Koikatsu: hitomigrad_000 is all 1.0 (white -> 100% base_color); 001..003 transition sub_color (0) -> base_color (1)
        // Gentler linear ColorBurn + Multiply preserves warm peach/terracotta & purple tones without crushing G/B to red.
        let iris_col = mix(mat.color2.rgb, mat.base_color.rgb, grad_t);
        let t_lin = clamp(iris_tex.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        let cb_col = clamp(vec3<f32>(1.0) - (vec3<f32>(1.0) - iris_col) / max(t_lin * 1.55, vec3<f32>(0.005)), vec3<f32>(0.0), vec3<f32>(1.0));
        let mul_col = iris_col * t_lin;
        let tex_luma = dot(t_lin, vec3<f32>(0.3333));
        let blend = clamp(mat.extra2.x * 0.75, 0.0, 1.0) * smoothstep(0.005, 0.05, tex_luma);
        var col = mix(mul_col, cb_col, blend);
        var a = iris_tex.a * in_iris;
        if (mat.surf_params2.x > 0.5 && ksox_under.a > 0.005) {
            let out_a = a + ksox_under.a * (1.0 - a);
            col = (col * a + ksox_under.rgb * ksox_under.a * (1.0 - a)) / max(out_a, 1e-4);
            a = out_a;
        }
        if (mat.surf_params2.y > 0.5) {
            col = mix(col, ksox_over.rgb, ksox_over.a);
            a = max(a, ksox_over.a);
        }

        if (mat.params.z > 0.5) {
            let hl_shift = (0.5 - clamp(mat.extra2.w, 0.0, 1.0)) * 0.10;
            let hl_uv = clamp(vec2<f32>(iris_uv.x, iris_uv.y - hl_shift), vec2<f32>(0.0), vec2<f32>(1.0));
            let hl = textureSample(t_mask, s_tex, hl_uv);
            col = mix(col, mat.color3.rgb * hl.rgb, hl.a * mat.color3.a);
            a = max(a, hl.a * mat.color3.a);
        }
        if (mat.extra.y > 0.5) {
            let hl2_shift = (0.5 - clamp(mat.params.w, 0.0, 1.0)) * 0.10;
            let hl2_uv = clamp(vec2<f32>(iris_uv.x, iris_uv.y - hl2_shift), vec2<f32>(0.0), vec2<f32>(1.0));
            let hl2 = textureSample(t_alpha_mask, s_tex, hl2_uv);
            col = mix(col, mat.color4.rgb * hl2.rgb, hl2.a * mat.color4.a);
            a = max(a, hl2.a * mat.color4.a);
        }
        return vec4<f32>(apply_lut(col), a);
    }

    if (kind == 4) {
        var c = mat.base_color;
        if (mat.params.y > 0.5) {
            let tex = textureSample(t_main, s_tex, in.uv);
            // Some mod eyelash textures (e.g. Katiaunder.png) encode shape only in alpha with black RGB.
            // If mat.extra2.w > 0.5 (eyeline/eyebrow mask mode) and tex.rgb is near-black, tint with base_color.
            let is_black_mask = mat.extra2.w > 0.5 && max(tex.r, max(tex.g, tex.b)) < 0.02;
            let rgb = select(tex.rgb * mat.base_color.rgb, mat.base_color.rgb, is_black_mask);
            c = vec4<f32>(rgb, tex.a * mat.base_color.a);
        }
        if (c.a < 0.03) {
            discard;
        }
        return vec4<f32>(apply_lut(c.rgb), c.a);
    }

    if (kind == 9) {
        // MatCap shader (e.g. BetterMatcap): sample spherical environment texture using view-space normal
        var n_m = normalize(in.world_normal);
        let v_m = normalize(scene.camera_pos.xyz - in.world_pos);
        if (dot(n_m, v_m) < 0.0) {
            n_m = -n_m;
        }
        let up_ref = select(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 1.0, 0.0), abs(v_m.y) < 0.99);
        let right_m = normalize(cross(up_ref, v_m));
        let up_m = cross(v_m, right_m);
        var mc_off = vec2<f32>(dot(n_m, right_m), -dot(n_m, up_m)) * 0.46;
        let mc_len = length(mc_off);
        if (mc_len > 0.46) {
            mc_off = mc_off * (0.46 / mc_len);
        }
        let mc_uv = vec2<f32>(0.5, 0.5) + mc_off;
        var mc = vec4<f32>(1.0);
        if (mat.params.y > 0.5) {
            mc = textureSample(t_main, s_tex, mc_uv);
        }
        let col_m = mc.rgb * mat.base_color.rgb;
        return vec4<f32>(apply_lut(col_m), mat.base_color.a);
    }

    if (kind == 8) {
        // Exact Koikatsu `Shader Forge/toon_glasses_lod0`:
        //   mat.base_color  = _Color4 (card Color4 + alpha)
        //   mat.color2      = _Color  (GlassColor, e.g. bright orange on reflective swim goggles)
        //   mat.extra2      = (_ColorInverse, _ColorSort, _RimPower, _)
        //   t_main          = _MainTex
        //   t_another_ramp  = _GlassRamp (present when mat.surf_params2.x > 0.5)
        var tex = vec4<f32>(1.0);
        if (mat.params.y > 0.5) {
            tex = textureSample(t_main, s_tex, in.uv);
        }
        var n_g = normalize(in.world_normal);
        let v_g = normalize(scene.camera_pos.xyz - in.world_pos);
        if (dot(n_g, v_g) < 0.0) {
            n_g = -n_g;
        }
        let l_g = normalize(scene.light_dir.xyz);
        let h_g = normalize(l_g + v_g);
        let refl = reflect(-v_g, n_g);

        var ramp_col = vec3<f32>(0.0);
        if (mat.surf_params2.x > 0.5) {
            let rh = abs(dot(refl, h_g));
            let ramp_u = clamp(dot(vec3<f32>(rh), n_g) * 0.5 + 0.5, 0.005, 0.995);
            ramp_col = textureSample(t_another_ramp, s_tex, vec2<f32>(ramp_u, 0.5)).rgb;
        }

        let rim_power = clamp(mat.extra2.z, 1.0, 9.0);
        let ndotv_g = clamp(dot(n_g, v_g), 0.0, 1.0);
        let fresnel = clamp(pow(max(1.0 - ndotv_g, 1e-5), rim_power) * 2.0 - 1.0, 0.0, 1.0);
        let spec_g = clamp(abs(dot(n_g, h_g)) * 4.0 - 3.8, 0.0, 1.0);

        let col_inv = clamp(mat.extra2.x, 0.0, 1.0);
        let col_sort = clamp(mat.extra2.y, 0.0, 1.0);
        let color4 = mat.base_color.rgb;
        let alpha4 = clamp(mat.base_color.a, 0.0, 1.0);
        let glass_color = mat.color2.rgb;

        let diff_col = (glass_color - color4) * (1.0 - col_sort);
        let base_tint = color4 + diff_col * col_inv;
        let glass_tint = color4 + diff_col * (1.0 - col_inv);

        let ndotl_abs = abs(dot(n_g, l_g));
        let sh_rgb = mix(mat.shadow_color.rgb, vec3<f32>(1.0), ndotl_abs);

        let tex_tinted = tex.rgb * base_tint;
        let base_lit = tex_tinted * sh_rgb;

        let amb_sh = vec3<f32>(0.55, 0.58, 0.64);
        let refl_sum = ramp_col + vec3<f32>(fresnel + spec_g);
        let glass_term = refl_sum * glass_tint + fresnel * amb_sh + base_lit;

        let col_g = clamp(glass_term * alpha4 + base_lit, vec3<f32>(0.0), vec3<f32>(1.0));
        let out_alpha = clamp(tex.a * alpha4, 0.0, 1.0);
        return vec4<f32>(apply_lut(col_g), out_alpha);
    }

    var tex_color = vec4<f32>(1.0);
    if (mat.params.y > 0.5) {
        let uv_main = select(in.uv, clamp(in.uv, vec2<f32>(0.002), vec2<f32>(0.998)), kind == 7);
        tex_color = textureSample(t_main, s_tex, uv_main);
    }
    let alpha_cut = select(select(0.05, 0.02, kind == 7), 0.5, kind == 2);
    if (tex_color.a < alpha_cut) {
        discard;
    }
    if (kind == 1 && mat.surf_params2.y > 0.5) {
        let am_skin = textureSample(t_line_mask, s_tex, in.uv);
        let keep_skin = select(am_skin.r, am_skin.r * am_skin.a, am_skin.a < 0.99);
        if (keep_skin < 0.5) {
            discard;
        }
    }

    var albedo = tex_color.rgb * mat.base_color.rgb;
    var nip_highlight = 0.0;
    if (kind == 1) {
        if (mat.surf_params2.x > 0.5) {
            let under_ksox = textureSample(t_another_ramp, s_tex, in.uv);
            albedo = mix(albedo, under_ksox.rgb, under_ksox.a);
        }
        if (mat.extra2.z > 1.5) {
            // Female Body (o_body_a): cf_body_00_mc ColorMask (G = genitalia/mucosa sub-color, B = nails)
            if (mat.params.z > 0.5) {
                let bmc = textureSample(t_mask, s_tex, in.uv);
                let mucosa_col = mix(mat.color2.rgb, mat.color4.rgb, 0.35);
                albedo = mix(albedo, tex_color.rgb * mucosa_col, clamp(bmc.g, 0.0, 1.0));
                albedo = mix(albedo, tex_color.rgb * mat.color3.rgb, clamp(bmc.b, 0.0, 1.0));
            }
            // Nipple / areola texture overlay mapped in UV2 around (0.5, 0.5)
            if (mat.extra.z > 0.5) {
                let raw_in = step(0.28, in.uv2.x) * step(in.uv2.x, 0.72) * step(0.28, in.uv2.y) * step(in.uv2.y, 0.72);
                let areola_scale = mix(0.62, 1.38, clamp(mat.extra2.x, 0.0, 1.0));
                let nip_uv = (in.uv2 - vec2<f32>(0.5, 0.5)) / areola_scale + vec2<f32>(0.5, 0.5);
                let box_in = step(0.01, nip_uv.x) * step(nip_uv.x, 0.99) * step(0.01, nip_uv.y) * step(nip_uv.y, 0.99);
                let nip = textureSample(t_overlay, s_tex, clamp(nip_uv, vec2<f32>(0.0), vec2<f32>(1.0)));
                let nip_m = lin_to_srgb(nip.rgb);
                let n_tint = mat.color4.rgb * (0.45 + 0.55 * nip_m.r);
                let n_crevice = n_tint * (1.0 - nip_m.b * 0.40);
                let n_col = mix(n_crevice, mix(mat.color4.rgb, vec3<f32>(1.0), 0.65), nip_m.g * 0.70);
                let n_alpha = nip.a * mat.color4.a * raw_in * box_in;
                albedo = mix(albedo, n_col, n_alpha);
                nip_highlight = n_alpha * (0.35 + nip_m.g * 1.4) * clamp(mat.extra2.y, 0.0, 1.0);
            }
        } else {
            // Face cheek blush (_Texture4 with exact Koikatsu _tex4uv = (0.5, 0.64, -0.33, -4.0))
            if (mat.params.z > 0.5) {
                let uv_u = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
                let sc_c = vec2<f32>(1.33, 5.0);
                let c_uv_u = (uv_u + vec2<f32>(0.5, 0.64) - vec2<f32>(1.0, 1.0)) * sc_c + vec2<f32>(0.5, 0.5);
                let c_uv = vec2<f32>(c_uv_u.x, 1.0 - c_uv_u.y);
                let c_in = step(0.0, c_uv.x) * step(c_uv.x, 1.0) * step(0.0, c_uv.y) * step(c_uv.y, 1.0);
                let cheek = textureSample(t_mask, s_tex, clamp(c_uv, vec2<f32>(0.0), vec2<f32>(1.0)));
                albedo = mix(albedo, cheek.rgb * mat.color2.rgb, cheek.a * mat.color2.a * c_in);
            }
            // Face lip (_overtex1 on UV1)
            if (mat.extra.z > 0.5) {
                let lip_in = step(0.002, in.uv1.x) * step(in.uv1.x, 0.998) * step(0.002, in.uv1.y) * step(in.uv1.y, 0.998);
                let lip = textureSample(t_overlay, s_tex, clamp(in.uv1, vec2<f32>(0.0), vec2<f32>(1.0)));
                albedo = mix(albedo, lip.rgb * mat.color4.rgb, lip.a * mat.color4.a * lip_in);
            }
            // Face eyeshadow (_overtex3 on UV3 = in.uv2)
            if (mat.extra.y > 0.5) {
                let es_in = step(0.0, in.uv2.x) * step(in.uv2.x, 1.0) * step(0.0, in.uv2.y) * step(in.uv2.y, 1.0);
                let es = textureSample(t_alpha_mask, s_tex, clamp(in.uv2, vec2<f32>(0.0), vec2<f32>(1.0)));
                albedo = mix(albedo, es.rgb * mat.color3.rgb, es.a * mat.color3.a * es_in);
            }
        }
    } else if (kind == 2) {
        if (mat.params.z > 0.5) {
            let mask = textureSample(t_mask, s_tex, in.uv);
            // Koikatsu create_hair mixes base/start/end in sRGB space before shader lighting
            let c_base = lin_to_srgb(mat.base_color.rgb);
            let c_start = lin_to_srgb(mat.color2.rgb);
            let c_end = lin_to_srgb(mat.color3.rgb);
            var hcol = mix(vec3<f32>(1.0), c_base, mask.r);
            hcol = mix(hcol, c_start, mask.g);
            hcol = mix(hcol, c_end, mask.b);
            albedo = tex_color.rgb * srgb_to_lin(hcol);
        } else if (mat.params.y > 0.5) {
            albedo = tex_color.rgb;
        }
    } else if (kind == 0) {
        let c1_base = lin_to_srgb(mat.base_color.rgb);
        let c2_base = lin_to_srgb(mat.color2.rgb);
        let c3_base = lin_to_srgb(mat.color3.rgb);
        let pat_uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
        var col1 = c1_base;
        if (mat.pat_uv3.z > 0.5) {
            let p1 = vec2<f32>(pat_uv.x * mat.pat_uv12.x, 1.0 - pat_uv.y * mat.pat_uv12.y);
            let pat1 = textureSample(t_pat1, s_tex, p1).r;
            let eff1 = max(pat1, 1.0 - mat.pat_color1.a);
            col1 = mix(lin_to_srgb(mat.pat_color1.rgb), c1_base, eff1);
        }
        var col2 = c2_base;
        if (mat.pat_uv3.w > 0.5) {
            let p2 = vec2<f32>(pat_uv.x * mat.pat_uv12.z, 1.0 - pat_uv.y * mat.pat_uv12.w);
            let pat2 = textureSample(t_pat2, s_tex, p2).r;
            let eff2 = max(pat2, 1.0 - mat.pat_color2.a);
            col2 = mix(lin_to_srgb(mat.pat_color2.rgb), c2_base, eff2);
        }
        var col3 = c3_base;
        if (mat.extra.w > 0.5) {
            let p3 = vec2<f32>(pat_uv.x * mat.pat_uv3.x, 1.0 - pat_uv.y * mat.pat_uv3.y);
            let pat3 = textureSample(t_pat3, s_tex, p3).r;
            let eff3 = max(pat3, 1.0 - mat.pat_color3.a);
            col3 = mix(lin_to_srgb(mat.pat_color3.rgb), c3_base, eff3);
        }
        if (mat.params.z > 0.5) {
            let mask = textureSample(t_mask, s_tex, in.uv);
            var mcol = mix(vec3<f32>(1.0), col1, mask.r);
            mcol = mix(mcol, col2, mask.g);
            mcol = mix(mcol, col3, mask.b);
            albedo = tex_color.rgb * srgb_to_lin(mcol);
        } else if (mat.extra2.y > 0.5) {
            albedo = tex_color.rgb * srgb_to_lin(col1);
        } else {
            albedo = tex_color.rgb;
        }
    } else if (kind != 7 && mat.params.z > 0.5) {
        let mask = textureSample(t_mask, s_tex, in.uv);
        let sum_m = mask.r + mask.g + mask.b;
        if (sum_m > 0.05) {
            let masked_tint = (mat.base_color.rgb * mask.r + mat.color2.rgb * mask.g + mat.color3.rgb * mask.b) / sum_m;
            albedo = tex_color.rgb * masked_tint;
        }
    }

    var hair_ao = 1.0;
    var cloth_ao = 1.0;
    var cloth_spec_mask = select(0.0, 1.0, kind == 0);
    var ar_mask = 0.0;
    var rim_mask = 1.0;
    if (mat.extra.x > 0.5) {
        let det = textureSample(t_detail, s_tex, in.uv);
        if (kind == 0) {
            // Shader Forge main_opaque: .g = crease/AO (threshold low weave so lit fabric stays vibrant), (1 - .r) = specular mask, .r * _DetailRLineR = AnotherRamp mask, .b = rim mask
            let crease_g = smoothstep(0.28, 0.90, det.g);
            cloth_ao = 1.0 - crease_g * 0.88;
            cloth_spec_mask = 1.0 - det.r;
            ar_mask = det.r * clamp(mat.surf_params2.z, 0.0, 1.0);
            rim_mask = 1.0 - det.b;
            albedo *= (1.0 - det.g * 0.12 - crease_g * 0.18);
        } else if (kind == 1) {
            if (mat.extra2.z < 1.5) {
                // Face detail mask (cat 400 LineMask: .g eyelid/mouth crease, .b subtle eye shadow; .r unused)
                let d_pow = clamp(mat.extra2.x, 0.0, 1.0);
                let line_w = max(det.g * 0.45, det.b * 0.55);
                albedo = mix(albedo, min(albedo * 0.62, mat.shadow_color.rgb * 0.68), line_w * d_pow);
                let face_srgb_r = lin_to_srgb(tex_color.rgb).r;
                // Only darken the narrow closed-mouth lip seam, not the open mouth interior cavity
                let mouth_seam = smoothstep(0.45, 0.72, face_srgb_r) * (1.0 - smoothstep(0.76, 0.88, face_srgb_r));
                albedo *= (1.0 - mouth_seam * 0.25);
            } else {
                albedo = mix(albedo, min(albedo * 0.62, mat.shadow_color.rgb * 0.70), det.g * 0.45);
            }
        } else if (kind == 2) {
            hair_ao = 1.0 - det.g;
            rim_mask = 1.0 - det.b;
        }
    }
    if (kind == 0 && mat.surf_params2.y > 0.5 && mat.surf_params2.y < 1.5) {
        let lm = textureSample(t_line_mask, s_tex, in.uv);
        let l_ink = clamp(lm.g * 0.65 + lm.r * 0.14, 0.0, 0.70);
        albedo *= (1.0 - l_ink);
        cloth_ao = min(cloth_ao, 1.0 - lm.g * 0.55);
    }

    let dp1 = dpdx(in.world_pos);
    let dp2 = dpdy(in.world_pos);
    let duv1 = dpdx(in.uv);
    let duv2 = dpdy(in.uv);
    var n = safe_normalize(in.world_normal);
    if (kind == 0 && mat.extra.z > 0.5) {
        // Auto-detect Unity DXT5nm (R==G==B==Y, A==X) vs standard RGB tangent normal map
        let tn = textureSample(t_overlay, s_tex, in.uv);
        let b_str = clamp(mat.surf_params2.w, 0.25, 1.2) * 0.42;
        let is_dxt5nm = (tn.w < 0.99) || (abs(tn.x - tn.z) < 0.02);
        let raw_x = select(tn.x, tn.w, is_dxt5nm);
        let nx = (raw_x * 2.0 - 1.0) * b_str;
        let ny = -(tn.y * 2.0 - 1.0) * b_str;
        let nz = sqrt(max(1.0 - nx * nx - ny * ny, 0.0001));
        let dp2p = cross(dp2, n);
        let dp1p = cross(n, dp1);
        let t_tan = dp2p * duv1.x + dp1p * duv2.x;
        let b_tan = dp2p * duv1.y + dp1p * duv2.y;
        let max_len2 = max(dot(t_tan, t_tan), dot(b_tan, b_tan));
        if (max_len2 > 1e-6) {
            let invmax = inverseSqrt(max_len2);
            n = normalize(t_tan * (nx * invmax) + b_tan * (ny * invmax) + n * nz);
        }
    }
    let l = normalize(scene.light_dir.xyz);
    let v = normalize(scene.camera_pos.xyz - in.world_pos);

    let ndotl = dot(n, l);
    let ramp_u = clamp(ndotl * 0.5 + 0.5, 0.01, 0.99);
    let ramp_v = (scene.ramp_params.x + 0.5) / 7.0;
    var ramp_val = textureSample(t_ramps, s_ramp, vec2<f32>(ramp_u, ramp_v)).r;
    if (kind == 0 && mat.surf_params2.x > 0.5 && mat.surf_params2.x < 1.5) {
        let ar_key = textureSample(t_another_ramp, s_tex, vec2<f32>(ramp_u, 0.5)).r;
        let ar_blend = clamp(max(mat.surf_params.w, mat.surf_color.w), 0.0, 1.0) * ar_mask;
        ramp_val = mix(ramp_val, ar_key, ar_blend);
    }

    let shadow_density = scene.camera_pos.w;
    let shadow_srgb = overlay_c(vec3<f32>(0.68, 0.68, 0.80), lin_to_srgb(mat.shadow_color.rgb));
    let mat_shad_lin = srgb_to_lin(shadow_srgb);
    let skin_shad_tint = mix(vec3<f32>(1.0), mat.shadow_color.rgb, 0.55) * vec3<f32>(0.88, 0.84, 0.86);
    let base_shadow = select(
        albedo * mat_shad_lin,
        albedo * skin_shad_tint,
        kind == 1
    );
    let shadow_extend = select(1.0, mat.params.w, kind == 0 || kind == 7);
    let raw_ramp = select(
        select(ramp_val, min(ramp_val, cloth_ao), kind == 0),
        min(ramp_val, hair_ao),
        kind == 2
    );
    let floor_lit = 1.0 - shadow_extend * shadow_density;
    let eff_ramp = select(raw_ramp, max(raw_ramp, floor_lit), kind == 0 || kind == 7);
    let eff_albedo = select(albedo, albedo * (1.0 - clamp(mat.surf_params.x, 0.0, 0.85) * 0.45), kind == 0);
    let shadow_col = mix(eff_albedo, base_shadow, shadow_density);
    // Keep open mouth cavity on face warm rich dark crimson matching Koikatsu (sRGB ~112,12,20 center -> 125,41,57 sides)
    // un-tinted by skin color and immune to Lut_Amount.png's dark black-crush.
    let is_face_mouth_cav = (kind == 1) && (mat.extra2.z < 1.5) && (tex_color.r < 0.35);
    var lit = mix(shadow_col, eff_albedo, eff_ramp);
    if (is_face_mouth_cav) {
        let cav_t = clamp((tex_color.r - 0.065) / 0.162, 0.0, 1.0);
        let cav_col = mix(vec3<f32>(0.155, 0.005, 0.009), vec3<f32>(0.215, 0.022, 0.040), cav_t);
        lit = mix(cav_col * 0.86, cav_col, eff_ramp);
    }

    // Koikatsu rim light, specular, AnotherRamp latex sheen, PBR metallic/smoothness & emission
    let ndotv = max(dot(n, v), 0.0);
    if (kind == 0) {
        let rim_exp = max(2.5 + mat.color4.z * 5.0, 0.1);
        let rim_c = clamp(pow(max(1.0 - ndotv, 1e-5), rim_exp), 0.0, 0.5) * mat.color4.w * scene.outline_color.w * rim_mask * smoothstep(-0.2, 0.5, ndotl);
        lit += mix(albedo, vec3<f32>(0.85, 0.90, 1.0), 0.45) * rim_c;
        let eff_spec_mask = cloth_spec_mask;
        let h = normalize(l + v);
        let ndoth = max(dot(n, h), 0.0);
        if (mat.color4.x > 0.02 && mat.color4.y > 0.001 && eff_spec_mask > 0.01) {
            let sp = clamp(mat.color4.x, 0.0, 1.0);
            // Matte fabrics/skirts have low _SpecularPower (0.05..0.35); scale specular by sp^2
            // and gate sharp glints to glossy materials (latex/vinyl/leather, sp > 0.45).
            let lobe = pow(max(ndoth, 1e-5), max(sp * 96.0, 12.0)) * (sp * sp * 0.42);
            let glint = smoothstep(0.25, 0.80, pow(max(ndoth, 1e-5), max(sp * 256.0, 32.0))) * smoothstep(0.45, 0.85, sp) * 0.45;
            let spec = clamp(lobe + glint, 0.0, 0.75) * mat.color4.y * eff_spec_mask * smoothstep(-0.15, 0.35, ndotl);
            lit += mix(albedo * 1.25, vec3<f32>(1.0), 0.72) * spec;
        }
        var pbr_metal = clamp(mat.surf_params.x, 0.0, 1.0);
        var pbr_smooth = clamp(mat.surf_params.y, 0.0, 1.0);
        if (mat.surf_params2.x > 1.5) {
            let mg = textureSample(t_another_ramp, s_tex, in.uv);
            pbr_metal = clamp(mg.r * max(mat.surf_params.x, 1.0), 0.0, 1.0);
            pbr_smooth = clamp(mg.a * max(mat.surf_params.y, 0.5), 0.0, 1.0);
        }
        if (pbr_metal > 0.04 || pbr_smooth > 0.55) {
            let sh_pbr = mix(14.0, 128.0, pbr_smooth);
            let spec_pbr = pow(max(ndoth, 1e-5), sh_pbr) * (0.12 + 0.55 * pbr_metal) * pbr_smooth * smoothstep(-0.1, 0.35, ndotl);
            let fres_pbr = pow(max(1.0 - ndotv, 1e-5), 4.0) * (0.10 + 0.30 * pbr_metal) * pbr_smooth;
            lit += mix(vec3<f32>(1.0), albedo * 1.3, pbr_metal) * (spec_pbr + fres_pbr);
        }
        if (mat.surf_params.z > 0.01) {
            var em_t = vec3<f32>(1.0);
            if (mat.surf_params2.y > 1.5) {
                em_t = textureSample(t_line_mask, s_tex, in.uv).rgb;
            }
            lit += em_t * mat.surf_color.rgb * mat.surf_params.z;
        }
    } else if (kind == 2) {
        // Exact Shader Forge/main_hair_front: HairGloss + rim applied before ShadowExtend shadow tint
        var hair_lit = albedo;
        if (mat.extra.y > 0.5) {
            let hg_u = ndotl * 0.02 + in.uv2.x + 0.99;
            let spec_h = mat.color4.w; // _SpeclarHeight (0.95)
            let hg_v_u = (spec_h - 1.0) * ndotv + (1.0 - in.uv2.y);
            let hg_uv_u = vec2<f32>(hg_u, hg_v_u) * mat.extra2.xy + mat.extra2.zw;
            let hg_uv = vec2<f32>(hg_uv_u.x, 1.0 - hg_uv_u.y);
            let hg = textureSample(t_alpha_mask, s_tex, hg_uv).r;
            hair_lit += vec3<f32>(hg * (ramp_val * 0.5 + 0.5) * rim_mask * 0.52);
        }
        let rim_exp = max(1.0 + mat.color4.y * 9.0, 0.1);
        let rim_c = clamp(pow(max(1.0 - ndotv, 1e-5), rim_exp) * 5.0 - 1.5, 0.0, 0.5) * mat.color4.z * scene.outline_color.w * rim_mask * smoothstep(-0.15, 0.6, ndotl);
        hair_lit += mix(albedo, vec3<f32>(0.88, 0.82, 1.0), 0.40) * rim_c;
        let hair_shad_tint = mat.shadow_color.rgb * vec3<f32>(0.54, 0.50, 0.60);
        let hair_shad = mix(hair_lit, hair_lit * hair_shad_tint, shadow_density);
        lit = mix(hair_shad, hair_lit, eff_ramp);
    } else {
        let rim = pow(max(1.0 - ndotv, 1e-5), 3.8) * scene.outline_color.w * smoothstep(-0.1, 0.6, ndotl);
        lit += albedo * rim * 0.10;
        if ((mat.params.w > 0.01 || nip_highlight > 0.01) && kind == 1) {
            let h = normalize(l + v);
            let skin_spec = pow(max(dot(n, h), 1e-5), 42.0) * mat.params.w * 0.05;
            let n_spec = pow(max(dot(n, h), 1e-5), 28.0) * nip_highlight * 0.16;
            lit += vec3<f32>(skin_spec + n_spec);
        }
    }

    let final_col = select(apply_lut(lit), lit, is_face_mouth_cav);
    return vec4<f32>(final_col, tex_color.a * mat.base_color.a);
}
