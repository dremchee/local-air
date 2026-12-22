// Four waves added up. values.x is the time in seconds.
void main() {
    float t = values.x;
    float v = sin(at.x * 10.0 + t) + sin(at.y * 8.0 + t * 1.3)
        + sin((at.x + at.y) * 6.0 + t * 0.7) + sin(length(at - 0.5) * 14.0 - t * 2.0);
    gl_FragColor = vec4(0.5 + 0.5 * sin(v), 0.5 + 0.5 * sin(v + 2.1),
                        0.5 + 0.5 * sin(v + 4.2), 1.0);
}
