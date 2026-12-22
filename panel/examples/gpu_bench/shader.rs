//! What fragment shaders of an add-on would cost on Mali-400, offscreen next
//! to the installed panel.
use super::egl::{Context, DITHER};
use air_display::Result;
use egui::{epaint::Vertex, pos2, Color32};
use std::{ffi::CStr, time::Instant};

const FRAMES: usize = 120;

const VERTEX: &CStr = c"
attribute vec2 pos;
attribute vec2 uv;
attribute vec4 color;
varying mediump vec2 at;
varying lowp vec4 tint;
void main(){
    gl_Position=vec4(pos,0.0,1.0);
    at=uv;
    tint=color;
}";

/// Four waves added up: a light effect.
const PLASMA: &CStr = c"
precision mediump float;
uniform vec2 time;
varying mediump vec2 at;
void main(){
    float t=time.x;
    float v=sin(at.x*10.0+t)+sin(at.y*8.0+t*1.3)+sin((at.x+at.y)*6.0+t*0.7)
        +sin(length(at-0.5)*14.0-t*2.0);
    gl_FragColor=vec4(0.5+0.5*sin(v),0.5+0.5*sin(v+2.1),0.5+0.5*sin(v+4.2),1.0);
}";

/// Three octaves of noise: fire, clouds, water.
const FIRE: &CStr = c"
precision mediump float;
uniform vec2 time;
varying mediump vec2 at;
float hash(vec2 p){ return fract(sin(mod(dot(p,vec2(12.9898,78.233)),6.2831))*437.585); }
float noise(vec2 p){
    vec2 i=floor(p), f=fract(p);
    f=f*f*(3.0-2.0*f);
    return mix(mix(hash(i),hash(i+vec2(1.0,0.0)),f.x),
               mix(hash(i+vec2(0.0,1.0)),hash(i+vec2(1.0,1.0)),f.x),f.y);
}
void main(){
    vec2 p=at*vec2(6.0,8.0)+vec2(0.0,time.x*3.0);
    float n=noise(p)*0.57+noise(p*2.0)*0.29+noise(p*4.0)*0.14;
    float heat=clamp(n*at.y*2.2-0.15,0.0,1.0);
    gl_FragColor=vec4(heat*1.6,heat*heat,heat*heat*heat*0.6,1.0);
}";

pub(super) fn run() -> Result<()> {
    let ctx = Context::new(false, None)?;
    let gl = ctx.gl();
    gl.viewport(720, 720);
    gl.enable(DITHER, false);
    for (name, source) in [("plasma", PLASMA), ("fire", FIRE)] {
        let program = gl.use_program(VERTEX, source)?;
        let time = gl.uniform(program, c"time");
        for side in [180_u32, 360, 720] {
            let end = side as f32 / 360. - 1.;
            let vertices = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(u, v)| Vertex {
                pos: pos2(
                    if u == 0. { -1. } else { end },
                    if v == 0. { -1. } else { end },
                ),
                uv: pos2(u, v),
                color: Color32::WHITE,
            });
            let mut times = Vec::new();
            for frame in 0..FRAMES + 5 {
                let before = Instant::now();
                gl.clear([0., 0., 0., 1.]);
                gl.set_pair(time, [frame as f32 / 30., 0.]);
                gl.draw(&vertices, &[0, 1, 2, 0, 2, 3]);
                gl.finish();
                // The first frames compile and warm up.
                if frame >= 5 {
                    times.push(before.elapsed().as_micros());
                }
            }
            gl.check()?;
            times.sort_unstable();
            println!(
                "shader={name} side={side} p50_us={} p95_us={}",
                times[times.len() / 2],
                times[times.len() * 95 / 100]
            );
        }
    }
    Ok(())
}
