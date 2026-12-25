#version 330 core
        precision mediump float;
        in vec3 vCol; in float vA; out vec4 o;
        void main() {
          float r = length(gl_PointCoord * 2.0 - 1.0);
          if (r > 1.0) discard;
          o = vec4(vCol * vA * exp(-r * r * 6.0) * 0.5, 1.0); // a sharp point
        }
