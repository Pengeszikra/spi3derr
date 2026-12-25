#version 330 core
precision highp float;
layout(location = 0) in vec4 aC; layout(location = 1) in vec4 aRect; layout(location = 2) in vec4 aPole; layout(location = 3) in vec4 aE1;
layout(location = 4) in vec4 aL; layout(location = 5) in vec4 aC0; layout(location = 6) in vec4 aC1; layout(location = 7) in vec4 aC2; layout(location = 8) in vec4 aC3;
flat out vec4 vC; flat out vec4 vPole; flat out vec4 vE1; flat out vec4 vL; flat out vec4 vC0; flat out vec4 vC1; flat out vec4 vC2; flat out vec4 vC3;
void main() {
  float cx[6] = float[6](0.0, 1.0, 0.0, 1.0, 1.0, 0.0);
  float cy[6] = float[6](0.0, 0.0, 1.0, 0.0, 1.0, 1.0);
  gl_Position = vec4(mix(aRect.x, aRect.z, cx[gl_VertexID]), mix(aRect.y, aRect.w, cy[gl_VertexID]), 0.0, 1.0);
  vC = aC; vPole = aPole; vE1 = aE1; vL = aL; vC0 = aC0; vC1 = aC1; vC2 = aC2; vC3 = aC3;
}
