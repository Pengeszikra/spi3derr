// OpenGL 3.3 core, loaded by name (no crate): the functions the window's renderer uses, as fields of `Gl`.
#![allow(non_snake_case, dead_code)]
use std::ffi::c_void;

pub type GLenum = u32;
pub type GLuint = u32;
pub type GLint = i32;
pub type GLsizei = i32;
pub type GLfloat = f32;
pub type GLboolean = u8;
pub type GLbitfield = u32;
pub type GLsizeiptr = isize;
pub type GLintptr = isize;
pub type GLchar = std::ffi::c_char;

pub const DEPTH_BUFFER_BIT: GLbitfield = 0x0100;
pub const COLOR_BUFFER_BIT: GLbitfield = 0x4000;
pub const POINTS: GLenum = 0x0000;
pub const LINES: GLenum = 0x0001;
pub const TRIANGLES: GLenum = 0x0004;
pub const TRIANGLE_STRIP: GLenum = 0x0005;
pub const DEPTH_TEST: GLenum = 0x0B71;
pub const BLEND: GLenum = 0x0BE2;
pub const SCISSOR_TEST: GLenum = 0x0C11;
pub const CULL_FACE: GLenum = 0x0B44;
pub const MULTISAMPLE: GLenum = 0x809D;
pub const POLYGON_OFFSET_FILL: GLenum = 0x8037;
pub const PROGRAM_POINT_SIZE: GLenum = 0x8642;
pub const FRAMEBUFFER_SRGB: GLenum = 0x8DB9;
pub const LEQUAL: GLenum = 0x0203;
pub const LESS: GLenum = 0x0201;
pub const SRC_ALPHA: GLenum = 0x0302;
pub const ONE_MINUS_SRC_ALPHA: GLenum = 0x0303;
pub const ONE_MINUS_SRC_COLOR: GLenum = 0x0301;
pub const ONE: GLenum = 1;
pub const ARRAY_BUFFER: GLenum = 0x8892;
pub const STATIC_DRAW: GLenum = 0x88E4;
pub const STREAM_DRAW: GLenum = 0x88E0;
pub const FLOAT: GLenum = 0x1406;
pub const UNSIGNED_BYTE: GLenum = 0x1401;
pub const FALSE: GLboolean = 0;
pub const TRUE: GLboolean = 1;
pub const VERTEX_SHADER: GLenum = 0x8B31;
pub const FRAGMENT_SHADER: GLenum = 0x8B30;
pub const COMPILE_STATUS: GLenum = 0x8B81;
pub const LINK_STATUS: GLenum = 0x8B82;
pub const TEXTURE_2D: GLenum = 0x0DE1;
pub const TEXTURE0: GLenum = 0x84C0;
pub const TEXTURE1: GLenum = 0x84C1;
pub const TEXTURE_3D: GLenum = 0x806F;
pub const TEXTURE_MIN_FILTER: GLenum = 0x2801;
pub const TEXTURE_MAG_FILTER: GLenum = 0x2800;
pub const TEXTURE_WRAP_S: GLenum = 0x2802;
pub const TEXTURE_WRAP_T: GLenum = 0x2803;
pub const CLAMP_TO_EDGE: GLint = 0x812F;
pub const LINEAR: GLint = 0x2601;
pub const NEAREST: GLint = 0x2600;
pub const RED: GLenum = 0x1903;
pub const R8: GLint = 0x8229;
pub const RGBA: GLenum = 0x1908;
pub const RGBA8: GLint = 0x8058;
pub const UNPACK_ALIGNMENT: GLenum = 0x0CF5;
pub const PACK_ALIGNMENT: GLenum = 0x0D05;
pub const VERSION: GLenum = 0x1F02;
pub const RENDERER: GLenum = 0x1F01;

macro_rules! gl_api {
    ($($name:ident: fn($($a:ty),*) $(-> $r:ty)?;)*) => {
        pub struct Gl { $(pub $name: unsafe extern "system" fn($($a),*) $(-> $r)?,)* }
        impl Gl {
            /// Every function by its name (glXGetProcAddress, dlsym…); the first missing one is the error.
            pub fn load(get: &mut dyn FnMut(&str) -> *const c_void) -> Result<Gl, String> {
                Ok(Gl { $($name: {
                    let p = get(stringify!($name));
                    if p.is_null() { return Err(format!("OpenGL: no {}", stringify!($name))); }
                    unsafe { std::mem::transmute::<*const c_void, unsafe extern "system" fn($($a),*) $(-> $r)?>(p) }
                },)* })
            }
        }
    };
}

gl_api! {
    glGetString: fn(GLenum) -> *const u8;
    glGetError: fn() -> GLenum;
    glViewport: fn(GLint, GLint, GLsizei, GLsizei);
    glScissor: fn(GLint, GLint, GLsizei, GLsizei);
    glClearColor: fn(GLfloat, GLfloat, GLfloat, GLfloat);
    glClear: fn(GLbitfield);
    glEnable: fn(GLenum);
    glDisable: fn(GLenum);
    glBlendFunc: fn(GLenum, GLenum);
    glDepthFunc: fn(GLenum);
    glDepthMask: fn(GLboolean);
    glPolygonOffset: fn(GLfloat, GLfloat);
    glGenVertexArrays: fn(GLsizei, *mut GLuint);
    glDeleteVertexArrays: fn(GLsizei, *const GLuint);
    glBindVertexArray: fn(GLuint);
    glGenBuffers: fn(GLsizei, *mut GLuint);
    glDeleteBuffers: fn(GLsizei, *const GLuint);
    glBindBuffer: fn(GLenum, GLuint);
    glBufferData: fn(GLenum, GLsizeiptr, *const c_void, GLenum);
    glVertexAttribPointer: fn(GLuint, GLint, GLenum, GLboolean, GLsizei, *const c_void);
    glEnableVertexAttribArray: fn(GLuint);
    glDisableVertexAttribArray: fn(GLuint);
    glCreateShader: fn(GLenum) -> GLuint;
    glShaderSource: fn(GLuint, GLsizei, *const *const GLchar, *const GLint);
    glCompileShader: fn(GLuint);
    glGetShaderiv: fn(GLuint, GLenum, *mut GLint);
    glGetShaderInfoLog: fn(GLuint, GLsizei, *mut GLsizei, *mut GLchar);
    glCreateProgram: fn() -> GLuint;
    glAttachShader: fn(GLuint, GLuint);
    glBindAttribLocation: fn(GLuint, GLuint, *const GLchar);
    glLinkProgram: fn(GLuint);
    glGetProgramiv: fn(GLuint, GLenum, *mut GLint);
    glGetProgramInfoLog: fn(GLuint, GLsizei, *mut GLsizei, *mut GLchar);
    glUseProgram: fn(GLuint);
    glGetUniformLocation: fn(GLuint, *const GLchar) -> GLint;
    glUniformMatrix4fv: fn(GLint, GLsizei, GLboolean, *const GLfloat);
    glUniform4f: fn(GLint, GLfloat, GLfloat, GLfloat, GLfloat);
    glUniform4fv: fn(GLint, GLsizei, *const GLfloat);
    glUniform3fv: fn(GLint, GLsizei, *const GLfloat);
    glUniform3f: fn(GLint, GLfloat, GLfloat, GLfloat);
    glUniform2f: fn(GLint, GLfloat, GLfloat);
    glUniform1f: fn(GLint, GLfloat);
    glUniform1i: fn(GLint, GLint);
    glDrawArrays: fn(GLenum, GLint, GLsizei);
    glDrawArraysInstanced: fn(GLenum, GLint, GLsizei, GLsizei);
    glVertexAttribDivisor: fn(GLuint, GLuint);
    glGenTextures: fn(GLsizei, *mut GLuint);
    glBindTexture: fn(GLenum, GLuint);
    glActiveTexture: fn(GLenum);
    glTexImage2D: fn(GLenum, GLint, GLint, GLsizei, GLsizei, GLint, GLenum, GLenum, *const c_void);
    glTexImage3D: fn(GLenum, GLint, GLint, GLsizei, GLsizei, GLsizei, GLint, GLenum, GLenum, *const c_void);
    glTexParameteri: fn(GLenum, GLenum, GLint);
    glPixelStorei: fn(GLenum, GLint);
    glReadPixels: fn(GLint, GLint, GLsizei, GLsizei, GLenum, GLenum, *mut c_void);
    glFinish: fn();
}

impl Gl {
    pub fn string(&self, e: GLenum) -> String {
        let p = unsafe { (self.glGetString)(e) };
        if p.is_null() {
            return String::new();
        }
        unsafe { std::ffi::CStr::from_ptr(p as *const std::ffi::c_char) }.to_string_lossy().into_owned()
    }
}
