#version 330 core
uniform vec4 uLight; uniform vec4 uSky; uniform vec4 uGround; uniform vec4 uEye; uniform vec4 uMat;
uniform vec4 uFx; uniform vec4 uFill; uniform vec4 uRim; uniform vec4 uFog;
uniform vec4 uLP[16]; uniform vec4 uLC[16]; uniform float uLN;
uniform int uLine; uniform int uDim;
uniform vec3 uOrg; // (the world's origin: the vertices are relative to the scene's middle, the patterns are not)
in vec3 vN; in vec3 vC; in vec3 vW; in vec4 vM; in float vS; in vec4 vP; in vec3 vEd; in vec3 vEs;
out vec4 outColor;
vec3 sC; vec4 sM; vec3 sW; float sS; // the surface: colour, (metal, rough, alpha, emit), where, soft

// ---- procedural surfaces (material.procedural): a line-by-line port of main.wgsl's (the same PCG hash: the same pattern)
uint pcg(uint v) {
  uint s = v * 747796405u + 2891336453u;
  uint w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
  return (w >> 22u) ^ w;
}
float hash3(ivec3 c, uint seed) {
  return float(pcg(uint(c.x) ^ pcg(uint(c.y) ^ pcg(uint(c.z) ^ pcg(seed))))) / 4294967295.0;
}
float vnoise(vec3 p, uint seed) {
  ivec3 i = ivec3(floor(p));
  vec3 f = fract(p);
  vec3 u = f * f * (3.0 - 2.0 * f);
  float a = mix(hash3(i, seed), hash3(i + ivec3(1, 0, 0), seed), u.x);
  float b = mix(hash3(i + ivec3(0, 1, 0), seed), hash3(i + ivec3(1, 1, 0), seed), u.x);
  float c = mix(hash3(i + ivec3(0, 0, 1), seed), hash3(i + ivec3(1, 0, 1), seed), u.x);
  float d = mix(hash3(i + ivec3(0, 1, 1), seed), hash3(i + ivec3(1, 1, 1), seed), u.x);
  return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}
float fbm(vec3 p, uint seed) {
  float s = 0.0;
  float a = 0.5;
  vec3 q = p;
  for (uint k = 0u; k < 5u; k++) {
    s += a * vnoise(q, seed + k * 101u);
    q *= 2.03;
    a *= 0.5;
  }
  return s / 0.96875;
}
float cells(vec3 p, uint seed) {
  ivec3 i = ivec3(floor(p));
  float best = 9.0;
  for (int z = -1; z <= 1; z++) for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
    ivec3 c = i + ivec3(x, y, z);
    vec3 o = vec3(hash3(c, seed), hash3(c, seed + 7u), hash3(c, seed + 13u));
    best = min(best, length(vec3(c) + o - p));
  }
  return best;
}
vec3 hexc(float r, float g, float b) { return vec3(r, g, b) / 255.0; }

vec2 edgeMask(vec3 ed, vec3 es) {
  vec2 e = vec2(0.0);
  for (int k = 0; k < 3; k++) {
    float near = 1.0 - smoothstep(0.0, 1.0, ed[k]);
    e = max(e, vec2(max(es[k], 0.0), max(-es[k], 0.0)) * near);
  }
  return e;
}

// pr: kind (1 rust, 2 marble, 3 wood, 4 granite, 5 patina, 6 worn; 7 cloud, 8 foliage: volume()), seed, scale, amount; e the shape; c, metal, rough in and out
void procedural(vec4 pr, vec3 w, vec3 n, vec2 e, inout vec3 col, inout float metal, inout float rough) {
  uint kind = uint(pr.x + 0.5);
  uint seed = uint(pr.y + 0.5) * 1013u + 17u;
  vec3 q = w / max(pr.z, 1e-4);
  float amount = pr.w;
  vec3 bc = col; float bm = metal; float br = rough;
  if (kind == 1u) {
    float streak = fbm(vec3(q.x * 3.0, q.y * 0.35, q.z * 3.0), seed + 5u);
    float r = fbm(q, seed) * 0.7 + fbm(q * 4.0, seed + 1u) * 0.3 + max(n.y, 0.0) * 0.12 + (streak - 0.5) * 0.35 + e.x * 0.35 + e.y * 0.45;
    float spots = 1.0 - smoothstep(0.08, 0.32, cells(q * 2.5, seed + 2u));
    float m = clamp(smoothstep(1.0 - amount - 0.1, 1.0 - amount + 0.1, r) + spots * amount * 0.8, 0.0, 1.0);
    float t = fbm(q * 2.0, seed + 3u);
    vec3 rc = mix(hexc(61.0, 36.0, 22.0), hexc(139.0, 58.0, 26.0), smoothstep(0.3, 0.6, t));
    rc = mix(rc, hexc(181.0, 86.0, 42.0), smoothstep(0.55, 0.8, t) * 0.8);
    col = mix(bc, rc, m);
    metal = bm * (1.0 - m);
    rough = mix(br, 0.92, m);
  } else if (kind == 2u) {
    float t = q.x * 0.8 + q.y * 0.45 + q.z * 0.3 + fbm(q * 0.9, seed) * (2.0 + 6.0 * amount);
    float v = pow(1.0 - abs(sin(t * 3.14159)), 4.0) * 0.75;
    float fine = pow(1.0 - abs(sin((t * 2.7 + fbm(q * 3.0, seed + 1u) * 3.0) * 3.14159)), 40.0) * 0.25;
    float cloud = fbm(q * 1.7, seed + 2u);
    col = mix(bc * (0.92 + 0.12 * cloud), bc * 0.28 + hexc(18.0, 20.0, 24.0), clamp(v + fine, 0.0, 1.0));
    metal = 0.0;
    rough = min(br, 0.22);
  } else if (kind == 3u) {
    float r = length(q.xz) + fbm(vec3(q.x, q.y * 0.15, q.z), seed) * (0.6 + 1.4 * amount);
    float ring = fract(r * 2.2);
    float late = smoothstep(0.55, 0.95, ring) * (1.0 - smoothstep(0.95, 1.0, ring));
    float grain = fbm(vec3(q.x * 14.0, q.y * 0.7, q.z * 14.0), seed + 1u);
    col = bc * (1.0 - 0.42 * late) * (0.88 + 0.22 * grain);
    metal = 0.0;
    rough = max(br, 0.6);
  } else if (kind == 4u) {
    float g = fbm(q * 0.8, seed);
    float dark = smoothstep(0.74 - amount * 0.16, 0.8 - amount * 0.16, vnoise(q * 24.0, seed + 1u));
    float light = smoothstep(0.78, 0.84, vnoise(q * 19.0 + vec3(17.0), seed + 2u));
    vec3 c = bc * (0.85 + 0.3 * g);
    c = mix(c, hexc(34.0, 32.0, 34.0), dark * 0.9);
    c = mix(c, hexc(236.0, 228.0, 222.0), light * 0.8);
    col = c;
    metal = 0.0;
    rough = mix(br, 0.45, 0.5);
  } else if (kind == 5u) {
    float r = fbm(q, seed) * 0.75 + fbm(q * 5.0, seed + 1u) * 0.25 + max(n.y, 0.0) * 0.18;
    float m = smoothstep(1.0 - amount - 0.12, 1.0 - amount + 0.12, r);
    float t = fbm(q * 3.0, seed + 2u);
    vec3 pc = mix(hexc(63.0, 140.0, 118.0), hexc(140.0, 205.0, 180.0), t);
    col = mix(bc, pc, m);
    metal = bm * (1.0 - m);
    rough = mix(br, 0.85, m);
  } else if (kind == 6u) {
    float nz = fbm(q * 3.0, seed);
    float chip = e.x * (0.2 + 1.6 * nz) + (vnoise(q * 12.0, seed + 1u) - 0.5) * 0.35;
    float wear = smoothstep(0.62 - amount * 0.4, 0.7 - amount * 0.4, chip);
    float grime = smoothstep(0.2, 0.9, e.y * (0.6 + 0.8 * fbm(q * 2.0, seed + 2u))) * (0.5 + 0.5 * amount);
    vec3 paint = bc * (0.9 + 0.15 * fbm(q * 1.5, seed + 3u));
    col = mix(paint, hexc(184.0, 181.0, 173.0), wear) * (1.0 - 0.55 * grime);
    metal = mix(bm, 1.0, wear);
    rough = mix(mix(br, 0.3, wear), 0.95, grime * 0.7);
  }
}

vec3 glowAt(vec3 p, vec3 n) {
  vec3 sum = vec3(0.0);
  for (int k = 0; k < 16; k++) {
    if (float(k) >= uLN) break;
    vec3 d = uLP[k].xyz - p;
    float dist = max(length(d), 0.001);
    float x = dist / uLP[k].w;
    float win = clamp(1.0 - x * x * x * x, 0.0, 1.0);
    win = win * win;
    float s = dist / (uLP[k].w * 0.25);
    float wrap = max((dot(n, d / dist) + 0.3) / 1.3, 0.0);
    sum += uLC[k].rgb * (win / (1.0 + s * s)) * wrap * 1.6;
  }
  return sum;
}

vec3 lights(vec3 n, vec3 v, float shin, float soft) {
  vec3 key = normalize(uLight.xyz);
  float ndl = dot(n, key);
  float diff = max((ndl + soft) / (1.0 + soft), 0.0);
  vec3 h = normalize(key + v);
  float spec = pow(max(dot(n, h), 0.0), shin) * step(0.0, ndl);
  float scat = soft * exp(-ndl * ndl * 5.0);
  if (uFx.w > 0.5) {
    diff = diff * 0.85;
    vec3 fl = normalize(uFill.xyz);
    diff = diff + max((dot(n, fl) + soft) / (1.0 + soft), 0.0) * uFill.w;
    vec3 rl = normalize(uRim.xyz);
    float edge = pow(1.0 - max(dot(n, v), 0.0), 2.5);
    diff = diff + max(dot(n, rl), 0.0) * edge * uRim.w * 2.0;
    vec3 rh = normalize(rl + v);
    spec = spec + pow(max(dot(n, rh), 0.0), shin) * step(0.0, dot(n, rl)) * uRim.w * 0.6 * edge;
  }
  return vec3(diff, spec, scat);
}

// the light on the surface sC, sM at sW (soft sS) with the normal n
vec4 lightUp(vec3 n) {
  vec3 v = normalize(uEye.xyz - sW);
  if (uLight.w > 0.5) {
    vec3 g = glowAt(sW, n) * (1.0 - sM.x);
    return vec4(clamp(sC * (min(sM.w, 1.0) + g), vec3(0.0), vec3(1.0)), sM.z);
  }
  float metal = sM.x;
  float rough = sM.y;
  vec3 hemi = mix(uGround.rgb, uSky.rgb, n.y * 0.5 + 0.5) * uMat.x * (uFx.w > 0.5 ? 0.7 : 1.0);
  float shin = mix(uMat.w * 7.0, uMat.w * 0.15, rough);
  vec3 lt = lights(n, v, shin, sS);
  float diff = lt.x * uMat.y;
  float spec = lt.y * mix(uMat.z, 1.0, metal) * mix(1.0, 0.35, rough);
  vec3 r = reflect(-v, n);
  vec3 env = mix(uGround.rgb * 1.2, uSky.rgb * 1.5, smoothstep(-0.25 - rough * 0.5, 0.25 + rough * 0.5, r.y));
  vec3 lit = sC * (hemi + vec3(diff)) * (1.0 - metal)
           + sC * env * metal * (1.0 - 0.6 * rough)
           + vec3(spec) * mix(vec3(1.0), sC, metal)
           + sC * vec3(1.0, 0.38, 0.26) * lt.z * 0.25 * (1.0 - metal);
  lit = lit + sC * glowAt(sW, n) * (1.0 - metal);
  lit = mix(lit, sC * 1.15, min(sM.w, 1.0));
  return vec4(clamp(lit, vec3(0.0), vec3(1.0)), sM.z);
}

vec4 shade() {
  vec3 n = normalize(vN);
  if (!gl_FrontFacing) n = -n;
  sC = vC;
  sM = vM;
  sW = vW;
  sS = vS;
  if (vP.x > 0.5) procedural(vP, sW + uOrg, n, edgeMask(vEd, vEs), sC, sM.x, sM.y);
  return lightUp(n);
}

// ---- volume procedurals (7 cloud, 8 foliage), baked into uVol (volume.ts): a port of main.wgsl's volume() (see there)
uniform sampler3D uVol;
vec4 vox(ivec3 cell, ivec3 org, ivec3 dims, int zoff) {
  ivec3 g = cell - org;
  if (any(lessThan(g, ivec3(0))) || any(greaterThanEqual(g, dims))) return vec4(0.0);
  return texelFetch(uVol, ivec3(g.x, g.y, g.z + zoff), 0);
}
vec4 fogAt(vec4 c, vec3 w) {
  if (uFog.w > 0.0) {
    float d = distance(uEye.xyz, w) * 2.0 / uFog.w;
    c.rgb = mix(c.rgb, uFog.rgb, 1.0 - exp(-d * d));
  }
  return c;
}
vec4 volume() {
  ivec3 org = ivec3(round(vEd));
  ivec3 dims = ivec3(round(vEs));
  int zoff = int(round(vP.y));
  uint kind = uint(vP.x + 0.5);
  float scale = max(vP.z, 1e-4);
  vec3 lo = vec3(org) * scale;
  vec3 hi = vec3(org + dims) * scale;
  vec3 eye = uEye.xyz + uOrg;
  bool inside = all(greaterThan(eye, lo)) && all(lessThan(eye, hi));
  if (gl_FrontFacing == inside) discard;
  vec3 d = normalize(vW + uOrg - eye);
  vec3 ds = mix(d, vec3(1e-6), vec3(lessThan(abs(d), vec3(1e-6))));
  vec3 ta = (lo - eye) / ds;
  vec3 tb = (hi - eye) / ds;
  float t0 = max(max(max(min(ta.x, tb.x), min(ta.y, tb.y)), min(ta.z, tb.z)), 0.0);
  float t1 = min(min(max(ta.x, tb.x), max(ta.y, tb.y)), max(ta.z, tb.z));
  if (t1 <= t0) discard;
  vec3 q0 = (eye + d * t0) / scale;
  ivec3 cell = ivec3(floor(q0));
  ivec3 st = ivec3(sign(d));
  vec3 inv = 1.0 / max(abs(d), vec3(1e-6));
  vec3 tDelta = inv * scale;
  vec3 tMax = t0 + mix(q0 - floor(q0), floor(q0) + 1.0 - q0, vec3(greaterThan(d, vec3(0.0)))) * inv * scale;
  vec3 ax = abs(d);
  int axis = (ax.x >= ax.y && ax.x >= ax.z) ? 0 : (ax.y >= ax.z ? 1 : 2);
  float t = t0;
  vec3 l = normalize(uLight.xyz);
  ivec3 lc = ivec3(round(l * 1.4));
  float span = float(min(dims.x, min(dims.y, dims.z))) * scale * 0.5;
  float tr = 1.0;
  vec3 col = vec3(0.0);
  int n = dims.x + dims.y + dims.z + 2;
  for (int k = 0; k < 400; k++) {
    if (k >= n || t >= t1) break;
    float tn = min(min(tMax.x, tMax.y), min(tMax.z, t1));
    vec4 v = vox(cell, org, dims, zoff);
    if (kind == 8u) {
      if (v.x > 0.5) {
        vec3 x = eye + d * t;
        vec3 nn = -vec3(axis == 0 ? float(st.x) : 0.0, axis == 1 ? float(st.y) : 0.0, axis == 2 ? float(st.z) : 0.0);
        sC = mix(vC, vC * vec3(1.35, 1.2, 0.55), v.z * 0.45) * (0.8 + 0.4 * fract(v.z * 7.31)) * v.y;
        sM = vM;
        sW = x - uOrg;
        sS = max(vS, 0.35);
        return fogAt(lightUp(nn), sW);
      }
    } else if (v.x > 0.0) {
      float sh = exp(-(vox(cell + lc, org, dims, zoff).x + vox(cell + lc * 2, org, dims, zoff).x) * 1.1);
      vec3 amb = mix(mix(uGround.rgb, uSky.rgb, 0.5) * 0.55, uSky.rgb * 0.9 + vec3(0.1), v.y);
      vec3 li = vC * (amb * 0.6 + vec3(1.0, 0.97, 0.92) * sh * 0.75);
      float al = 1.0 - exp(-v.x * (tn - t) / span * 6.0);
      col += tr * al * li;
      tr *= 1.0 - al;
      if (tr < 0.02) break;
    }
    t = tn;
    if (tMax.x <= tMax.y && tMax.x <= tMax.z) { cell.x += st.x; tMax.x += tDelta.x; axis = 0; }
    else if (tMax.y <= tMax.z) { cell.y += st.y; tMax.y += tDelta.y; axis = 1; }
    else { cell.z += st.z; tMax.z += tDelta.z; axis = 2; }
  }
  if (kind == 8u || tr > 0.995) discard;
  float al = 1.0 - tr;
  return fogAt(vec4(clamp(col / al, vec3(0.0), vec3(1.0)), al * vM.z / 0.99), eye + d * t0 - uOrg);
}

void main() {
  if (uLine == 0 && vP.x > 6.5 && min(vEs.x, min(vEs.y, vEs.z)) > 0.0) {
    outColor = volume();
    if (uDim == 1) outColor.rgb = outColor.rgb * 0.35 + 6.0 / 255.0;
    return;
  }
  vec4 c;
  if (uLine == 1) {
    // the edges: dark on the lit picture, light when there is no light (3Draft's fsl)
    float g = uLight.w > 0.5 ? 0.85 : 0.0;
    c = vec4(g, g, g, uLight.w > 0.5 ? 0.55 : 0.4);
  } else {
    c = shade();
    if (uDim == 1) c.rgb = c.rgb * 0.35 + 6.0 / 255.0;
  }
  if (uFog.w > 0.0) {
    float d = distance(uEye.xyz, vW) * 2.0 / uFog.w;
    c.rgb = mix(c.rgb, uFog.rgb, 1.0 - exp(-d * d));
  }
  outColor = c;
}
