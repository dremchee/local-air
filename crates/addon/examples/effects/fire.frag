// Noise that rises and is hot at the bottom. values.x is the time in seconds.
float hash(vec2 p) {
    return fract(sin(mod(dot(p, vec2(12.9898, 78.233)), 6.2831)) * 437.585);
}

float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}

void main() {
    vec2 p = at * vec2(6.0, 8.0) + vec2(0.0, values.x * 3.0);
    float n = noise(p) * 0.57 + noise(p * 2.0) * 0.29 + noise(p * 4.0) * 0.14;
    float heat = clamp(n * at.y * 2.2 - 0.15, 0.0, 1.0);
    gl_FragColor = vec4(min(heat * 1.6, 1.0), heat * heat, heat * heat * heat * 0.6, 1.0);
}
