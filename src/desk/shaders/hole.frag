#version 330 core
        precision highp float;
        uniform vec3 uEye, uF, uR, uU, uC, uN, uE1;
        uniform vec2 uOff;
        uniform vec2 uHalf; // (the picture's half width and height, panel pixels)
        uniform float uK, uRs, uScale, uH, uIn, uOut, uB, uCore;
        out vec4 o;
        float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
        float vnoise(vec2 p) {
          vec2 i = floor(p);
          vec2 f = fract(p);
          f = f * f * (3.0 - 2.0 * f);
          return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
        }
        // the same noise, periodic in x with period per (an integer): round the disc the gas closes up without a seam
        float hashP(vec2 i, float per) { i.x = mod(i.x, per); return hash(i); }
        float pnoise(vec2 p, float per) {
          vec2 i = floor(p);
          vec2 f = fract(p);
          f = f * f * (3.0 - 2.0 * f);
          return mix(mix(hashP(i, per), hashP(i + vec2(1.0, 0.0), per), f.x), mix(hashP(i + vec2(0.0, 1.0), per), hashP(i + vec2(1.0, 1.0), per), f.x), f.y);
        }
        float pfbm(vec2 p, float per) {
          float s = 0.0;
          float a = 0.5;
          for (int i = 0; i < 4; i++) { s += a * pnoise(p, per); p = p * 2.0 + vec2(1.7, 9.2); per *= 2.0; a *= 0.5; }
          return s;
        }
        float fbm(vec2 p) { // clumpy gas: four octaves
          float s = 0.0;
          float a = 0.5;
          for (int i = 0; i < 4; i++) { s += a * vnoise(p); p = p * 2.03 + vec2(1.7, 9.2); a *= 0.5; }
          return s;
        }
        void main() {
          vec2 q = vec2(gl_FragCoord.x - uOff.x, uH - (gl_FragCoord.y - uOff.y)) / uScale;           // panel pixels
          vec3 dir = normalize(uF + (q.x - uHalf.x) / uK * uR - (q.y - uHalf.y) / uK * uU);
          vec3 p = (uEye - uC) / uRs;                                              // the hole's own units: horizon radius 1
          vec3 v = dir;
          float B = uB;                                                            // nothing bends noticeably beyond this
          float b = dot(p, v);
          float c = dot(p, p) - B * B;
          float disc = b * b - c;
          if (disc < 0.0) discard;
          float t0 = -b - sqrt(disc);
          if (t0 > 0.0) p += v * t0;
          float h2 = dot(cross(p, v), cross(p, v));
          vec3 E2 = cross(uN, uE1);
          vec3 col = vec3(0.0);
          float a = 0.0;
          float minR = 1e9;
          for (int i = 0; i < 150; i++) {
            float r = length(p);
            minR = min(minR, r);
            if (r < uCore) { a = 1.0; break; }                                     // into the black ball: the shadow
            float dt = clamp(0.07 * r, 0.015, 0.5);
            vec3 pn = p + v * dt;
            v = normalize(v - 1.5 * h2 * p / pow(r, 5.0) * dt);                   // the bending
            float s0 = dot(p, uN);
            float s1 = dot(pn, uN);
            if (s0 * s1 < 0.0) {
              vec3 x = mix(p, pn, s0 / (s0 - s1));
              float rr = length(x);
              if (rr > uIn && rr < uOut) {
                vec3 tang = normalize(cross(uN, x));                               // the disc turns this way
                float dop = 1.0 + 0.45 * dot(tang, -v);                            // the side coming at us is brighter
                float t = (rr - uIn) / (uOut - uIn);                               // 0 at the inner edge, 1 at the outer
                float heat = pow(uIn / rr, 1.25);
                float ang = atan(dot(x, E2), dot(x, uE1));
                // gas in rings, sheared round (the inner part has gone round further): clumps along the orbit
                float u = ang / 6.2831853;                                           // 0..1 round the disc (with a jump of 1)
                float gas = pfbm(vec2(u * 19.0 + 7.0 / sqrt(rr), rr * 2.6), 19.0) * 1.35;
                gas *= 0.55 + 0.45 * pfbm(vec2(u * 6.0, rr * 9.0), 6.0);
                // the colour of very hot gas: white with a touch of blue inside, warmer white further out; the Doppler shift turns
                // the side coming at us bluer (and brighter), the side going away redder (and dimmer)
                vec3 base = mix(vec3(0.82, 0.88, 1.0), vec3(1.0, 0.9, 0.78), smoothstep(0.0, 0.8, t));
                float shift = clamp((dop - 1.0) * 2.4, -1.0, 1.0);
                vec3 tint = shift > 0.0 ? mix(base, vec3(0.62, 0.74, 1.0), shift) : mix(base, vec3(1.0, 0.42, 0.14), -shift);
                vec3 dc = tint * (0.45 + 2.2 * heat) * dop * dop * dop * gas;
                float da = smoothstep(1.0, 0.55, t) * smoothstep(0.0, 0.06, t) * clamp(gas * 0.95, 0.0, 0.9);
                col += (1.0 - a) * dc * da;
                a += (1.0 - a) * da;
                if (a > 0.985) break;
              }
            }
            p = pn;
            if (r > B + 0.5 && dot(p, v) > 0.0) break;                             // got away
          }
          float ring = exp(-pow((minR - 1.52) * 7.0, 2.0)) * (1.0 - a);           // the photon ring: rays that nearly circled
          col += vec3(0.95, 0.92, 1.0) * ring * 0.9;
          a = max(a, ring * 0.6);
          o = vec4(col, a);                                                        // (premultiplied)
        }
