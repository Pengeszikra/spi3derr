#version 330 core
precision highp float;
uniform mat4 uInv; uniform mat4 uVpR; uniform vec4 uRes; uniform vec2 uOff; // (uOff: the picture's corner in the window: gl_FragCoord counts from the window's)
flat in vec4 vC; flat in vec4 vPole; flat in vec4 vE1; flat in vec4 vL; flat in vec4 vC0; flat in vec4 vC1; flat in vec4 vC2; flat in vec4 vC3;
out vec4 frag;
float ph(vec3 p) { return fract(sin(dot(p, vec3(127.1, 311.7, 74.7))) * 43758.5453); }
float pn(vec3 x) {
  vec3 i = floor(x); vec3 f = fract(x); vec3 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(mix(ph(i), ph(i + vec3(1, 0, 0)), u.x), mix(ph(i + vec3(0, 1, 0)), ph(i + vec3(1, 1, 0)), u.x), u.y),
             mix(mix(ph(i + vec3(0, 0, 1)), ph(i + vec3(1, 0, 1)), u.x), mix(ph(i + vec3(0, 1, 1)), ph(i + vec3(1, 1, 1)), u.x), u.y), u.z);
}
float fbm(vec3 x) { float a = 0.5, s = 0.0; for (int k = 0; k < 5; k++) { s += a * pn(x); x = x * 2.03 + vec3(1.7, 9.2, 3.1); a *= 0.5; } return s; }
float ringOp(float r, float inner, float outer, float seed) {
  if (r < inner || r > outer) return 0.0;
  float t = (r - inner) / (outer - inner);
  float a = 0.35 + 0.45 * smoothstep(0.15, 0.45, t) - 0.25 * smoothstep(0.85, 1.0, t);
  a *= 0.75 + 0.25 * sin(r * 211.0 + seed) * sin(r * 57.0);
  a *= 1.0 - 0.92 * (1.0 - smoothstep(0.0, 0.02, abs(t - 0.62)));
  return clamp(a, 0.0, 0.95);
}
vec3 surf(vec3 n, vec3 lp, vec3 view) {
  float kind = vPole.w, seed = vE1.w, detail = vC2.w;
  bool spot = fract(vC3.w * 0.5) > 0.25; float time = floor(vC3.w * 0.5);
  vec3 L = vL.xyz; float ndl = dot(n, L);
  float lit = smoothstep(-0.08, 0.25, ndl) * (0.25 + 0.75 * max(ndl, 0.0)) + 0.025;
  vec3 s = vec3(seed * 0.37, seed * 0.11, seed * 0.73);
  vec3 col = vC0.rgb; vec3 extra = vec3(0.0);
  if (kind > 4.5) {
    float v = fbm(lp * 4.0 + s);
    col = mix(vC0.rgb, vC1.rgb, smoothstep(0.3, 0.7, v));
    float cr = abs(fbm(lp * 7.0 + s * 1.3) - 0.5) + abs(fbm(lp * 19.0 + s) - 0.5) * 0.4;
    extra = vC2.rgb * (1.0 - smoothstep(0.0, 0.07, cr)) * 1.3 + vC2.rgb * smoothstep(0.62, 0.8, fbm(lp * 2.0 + s)) * 0.35;
  } else if (kind < 0.5) {
    float v = fbm(lp * 3.0 + s), w = fbm(lp * 11.0 + s * 1.7);
    col = mix(vC0.rgb, vC1.rgb, smoothstep(0.35, 0.7, v)) * (0.8 + 0.4 * w);
    col = mix(col, vC2.rgb, smoothstep(0.58, 0.66, fbm(lp * 1.6 + s * 0.3)) * 0.85);
    if (detail > 0.0) col = mix(col, vec3(0.95, 0.94, 0.92), smoothstep(1.0 - detail, 1.0 - detail * 0.6, abs(lp.y)));
  } else if (kind < 1.5 || (kind > 2.5 && kind < 3.5)) {
    bool ice = kind > 2.5;
    float nb = detail > 0.0 ? detail : (ice ? 5.0 : 14.0);
    float warp = fbm(lp * vec3(2.0, 7.0, 2.0) + s + vec3(time * 0.01, 0.0, 0.0));
    float b = 0.5 + 0.5 * sin((lp.y + (warp - 0.5) * 0.12) * nb * 3.14159);
    col = mix(vC0.rgb, vC1.rgb, ice ? 0.5 + (b - 0.5) * 0.35 : b);
    col = mix(col, vC2.rgb, smoothstep(0.62, 0.9, fbm(lp * vec3(5.0, 16.0, 5.0) + s)) * (ice ? 0.15 : 0.45));
    if (spot) {
      vec2 q = vec2((atan(lp.z, lp.x) - 0.8) * 1.6, (lp.y + 0.36) * 4.2);
      col = mix(col, vC2.rgb * 1.05, (1.0 - smoothstep(0.55, 0.9, length(q))) * 0.9);
    }
  } else if (kind < 2.5) {
    float sea = detail > 0.0 ? detail : 0.5;
    float h = fbm(lp * 2.2 + s) * 0.75 + fbm(lp * 6.0 + s) * 0.25;
    float land = smoothstep(sea, sea + 0.012, h);
    vec3 ocean = mix(vC0.rgb * 0.55, vC0.rgb, smoothstep(sea - 0.12, sea, h));
    float dry = smoothstep(0.35, 0.65, fbm(lp * 3.5 + s * 2.0)) * (1.0 - smoothstep(0.35, 0.7, abs(lp.y)));
    vec3 ground = mix(vC1.rgb, vC2.rgb, dry) * (0.85 + 0.3 * fbm(lp * 14.0));
    col = mix(ocean, ground, land);
    col = mix(col, vec3(0.93, 0.95, 0.97), smoothstep(0.76, 0.84, abs(lp.y) + (h - 0.5) * 0.25));
    float cl = smoothstep(0.52, 0.72, fbm(lp * vec3(3.0, 5.0, 3.0) + s * 3.0 + vec3(time * 0.004, 0.0, 0.0)));
    float spec = pow(max(dot(reflect(-L, n), view), 0.0), 60.0) * 0.6 * (1.0 - land) * (1.0 - cl) * max(ndl, 0.0);
    if (spot) extra = vec3(1.0, 0.75, 0.4) * step(0.62, fbm(lp * 38.0 + s)) * land * (1.0 - cl) * smoothstep(0.02, -0.2, ndl) * 0.9;
    col = mix(col, vec3(0.97), cl * 0.92);
    extra += vec3(spec);
  } else {
    float w = fbm(lp * vec3(3.0, 8.0, 3.0) + fbm(lp * 2.0 + s) * 1.5 + s);
    col = mix(vC0.rgb, vC1.rgb, w);
    col = mix(col, vC2.rgb, smoothstep(0.6, 0.85, fbm(lp * 6.0 + s)) * 0.3);
  }
  vec3 rim = vC1.w > 0.0 ? vC3.rgb * pow(1.0 - max(dot(n, view), 0.0), 3.0) * smoothstep(-0.2, 0.3, ndl) * 0.9 : vec3(0.0);
  return col * lit + rim + extra;
}
float pdepth(vec3 p) {
  vec4 k = uVpR * vec4(p, 1.0);
  if (uRes.z > 0.0) return clamp(log2(max(1e-6, uRes.z * k.w + 1.0)) / log2(uRes.z * 1e12 + 1.0), 0.0, 1.0);
  return clamp(k.z / k.w, 0.0, 1.0);
}
void main() {
  vec2 ndc = vec2((gl_FragCoord.x - uOff.x) / uRes.x * 2.0 - 1.0, (gl_FragCoord.y - uOff.y) / uRes.y * 2.0 - 1.0);
  vec4 hh = uInv * vec4(ndc, 0.0, 1.0);
  vec3 dir = normalize(hh.xyz / hh.w);
  vec3 c = vC.xyz; float R = vC.w;
  vec3 pole = vPole.xyz, e1 = vE1.xyz, e2 = cross(pole, e1);
  float b = dot(c, dir); vec3 hv = c - dir * b; float dd = dot(hv, hv);
  float tS = dd <= 1.0 ? b - sqrt(1.0 - dd) : -1.0;
  float tR = -1.0, rr = 0.0, inner = vL.w, outer = vC0.w;
  if (outer > 0.0) { float den = dot(dir, pole); if (abs(den) > 1e-6) { tR = dot(c, pole) / den; rr = length(dir * tR - c); } }
  vec3 col = vec3(0.0); float a = 0.0, t = -1.0;
  if (tS > 0.0) {
    vec3 n = dir * tS - c;
    col = surf(n, vec3(dot(n, e1), dot(n, pole), dot(n, e2)), -dir);
    if (outer > 0.0) { float den = dot(vL.xyz, pole); if (abs(den) > 1e-4) { float sR = -dot(n, pole) / den; if (sR > 0.0) col *= 1.0 - 0.75 * ringOp(length(n + vL.xyz * sR), inner, outer, vE1.w); } }
    a = 1.0; t = tS;
  }
  if (tR > 0.0 && (tS < 0.0 || tR < tS)) {
    float op = ringOp(rr, inner, outer, vE1.w);
    if (op > 0.0) {
      vec3 q = dir * tR - c; float lb = dot(q, vL.xyz); vec3 lh = q - vL.xyz * lb;
      float shade = (lb < 0.0 && dot(lh, lh) < 1.0) ? 0.08 : 1.0;
      float lit = (0.35 + 0.65 * abs(dot(pole, vL.xyz))) * shade;
      col = mix(col, vC3.rgb * (0.75 + 0.25 * sin(rr * 90.0)) * lit, op); a = max(a, op);
      if (t < 0.0) t = tR;
    }
  }
  if (a < 1.0 && vC1.w > 0.0) {
    float atm = vC1.w, r = sqrt(dd);
    if (r > 1.0 && r < 1.0 + atm * 1.5 && b > 0.0) {
      float k = 1.0 - (r - 1.0) / (atm * 1.5);
      vec3 nh = normalize(-hv);
      float ha = k * k * smoothstep(-0.3, 0.4, dot(nh, vL.xyz)) * 0.85;
      col = col * a + vC3.rgb * ha * (1.0 - a); a = max(a, ha);
      if (t < 0.0) t = b;
    }
  }
  if (a <= 0.001) discard;
  frag = vec4(col, a);
  gl_FragDepth = pdepth(dir * t * R * 0.9995);
}
