#version 330 core
        in vec3 aPos; in float aRad; in vec3 aCol; in float aLum;
        uniform vec3 uEye, uF, uR, uU; uniform float uK, uDpr; uniform vec2 uHalf; // (uHalf: the picture's half width and height: it need not be square)
        uniform vec4 uHole; // a black hole's shadow on screen (x, y in panel pixels from the middle, radius, its depth); radius 0: none
        out vec3 vCol; out float vA;
        void main() {
          vec3 d = aPos - uEye;
          float depth = dot(d, uF);
          if (depth < 1e-3) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); gl_PointSize = 0.0; vA = 0.0; vCol = vec3(0.0); return; }
          vec2 sp = vec2(dot(d, uR), dot(d, uU)) / depth * uK;
          if (uHole.z > 0.0 && depth > uHole.w && distance(sp, uHole.xy) < uHole.z) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); gl_PointSize = 0.0; vA = 0.0; vCol = vec3(0.0); return; } // behind the hole: hidden by its shadow
          gl_Position = vec4(sp / uHalf, 0.0, 1.0);
          float nat = aRad * uK / depth;                      // what its radius would be in pixels
          float px = clamp(nat, 1.3, 2.4);                    // ... but it stays a point
          gl_PointSize = px * 2.0 * uDpr;
          float a = aLum * (nat < 1.3 ? (nat / 1.3) * (nat / 1.3) : 1.0) * (1.0 + 0.6 * smoothstep(1.3, 12.0, nat));
          a *= 1.0 - smoothstep(400.0, 1600.0, nat);          // only at the very end: the real neighbourhood stars stand there
          vA = a; vCol = aCol;
        }
