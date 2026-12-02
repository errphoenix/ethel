pub mod glsl;
pub mod source;
pub mod uniform;

pub use crate::shader_glsl_ssbo;
use crate::state::data;

use std::{hash::Hash, str::FromStr};

use janus::{GlProperty, gl};

pub use glsl::{
    Glsl, GlslAlloc, GlslAttribute, GlslLib, GlslStorage, GlslStruct, GlslType, ShadingVersion,
};
pub use uniform::GlslUniform;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShaderKind {
    Compute,
    TesselationEval,
    TesselationCtl,
    Vertex,
    Geometry,
    Pixel,
}
impl ShaderKind {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Compute => "comp",
            Self::TesselationEval => "tese",
            Self::TesselationCtl => "tesc",
            Self::Vertex => "vert",
            Self::Geometry => "geom",
            Self::Pixel => "frag",
        }
    }
}
impl std::fmt::Display for ShaderKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}
impl janus::GlProperty for ShaderKind {
    fn property_enum(self) -> u32 {
        match self {
            ShaderKind::Vertex => janus::gl::VERTEX_SHADER,
            ShaderKind::Pixel => janus::gl::FRAGMENT_SHADER,
            ShaderKind::Compute => janus::gl::COMPUTE_SHADER,
            ShaderKind::Geometry => janus::gl::GEOMETRY_SHADER,
            ShaderKind::TesselationEval => janus::gl::TESS_EVALUATION_SHADER,
            ShaderKind::TesselationCtl => janus::gl::TESS_CONTROL_SHADER,
        }
    }
}

pub const SHADER_SOURCE_OUTPUT: &str = "target/shaders/glsl";

pub fn generate_blank() -> ShaderHandle {
    let program = unsafe { janus::gl::CreateProgram() };
    ShaderHandle { program }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShaderUnit {
    pub kind: ShaderKind,
    shader_obj: u32,
}

const SHADER_INFOLOG_LEN: usize = 1024;

static mut SHADER_INFOLOG_BYTES: [i8; SHADER_INFOLOG_LEN] = [0i8; SHADER_INFOLOG_LEN];

/// Compile shader unit from SPIR-V source using the default `main` entrypoint.
pub fn compile_shader_unit_spirv<'r>(
    spirv_source: &[u8],
    shader_kind: ShaderKind,
) -> Result<ShaderUnit, std::borrow::Cow<'r, str>> {
    compile_shader_unit_spirv_with_entrypoint(spirv_source, "main", shader_kind)
}

/// Compile shader unit from SPIR-V source using a custom `entrypoint`.
pub fn compile_shader_unit_spirv_with_entrypoint<'r>(
    spirv_source: &[u8],
    entrypoint: &str,
    shader_kind: ShaderKind,
) -> Result<ShaderUnit, std::borrow::Cow<'r, str>> {
    let shader_obj = unsafe { janus::gl::CreateShader(shader_kind.property_enum()) };

    #[allow(static_mut_refs)]
    {
        let mut compile_status = 0;

        unsafe {
            let c_ep = std::ffi::CString::from_str(entrypoint).unwrap();

            janus::gl::ShaderBinary(
                1,
                &shader_obj,
                janus::gl::SHADER_BINARY_FORMAT_SPIR_V,
                spirv_source.as_ptr() as *const _,
                spirv_source.len() as i32,
            );
            janus::gl::SpecializeShader(
                shader_obj,
                c_ep.as_ptr(),
                0,
                std::ptr::null(),
                std::ptr::null(),
            );
            janus::gl::GetShaderiv(shader_obj, janus::gl::COMPILE_STATUS, &mut compile_status);
        }

        if compile_status as u8 != janus::gl::TRUE {
            let mut log_string_len = 0;

            unsafe {
                janus::gl::GetShaderInfoLog(
                    shader_obj,
                    SHADER_INFOLOG_LEN as i32,
                    &mut log_string_len,
                    SHADER_INFOLOG_BYTES.as_mut_ptr(),
                );
            }

            let log_contents = unsafe { std::ffi::CStr::from_ptr(SHADER_INFOLOG_BYTES.as_ptr()) }
                .to_string_lossy();

            tracing::info!(
                "Failed to compile {} shader (handle={}) from SPIR-V source:\n{}",
                shader_kind,
                shader_obj,
                log_contents
            );

            unsafe {
                janus::gl::DeleteShader(shader_obj);
            }

            return Err(log_contents);
        }
    }

    Ok(ShaderUnit {
        kind: shader_kind,
        shader_obj,
    })
}

pub fn compile_shader_unit(
    source: &str,
    shader_kind: ShaderKind,
) -> Result<ShaderUnit, std::borrow::Cow<'_, str>> {
    let shader_obj = unsafe { janus::gl::CreateShader(shader_kind.property_enum()) };

    #[allow(static_mut_refs)]
    {
        let mut compile_status = 0;

        unsafe {
            let c_src = std::ffi::CString::from_str(source).unwrap();

            janus::gl::ShaderSource(shader_obj, 1, &c_src.as_ptr(), std::ptr::null());
            janus::gl::CompileShader(shader_obj);
            janus::gl::GetShaderiv(shader_obj, janus::gl::COMPILE_STATUS, &mut compile_status);
        }

        if compile_status as u8 != janus::gl::TRUE {
            let mut log_string_len = 0;

            unsafe {
                janus::gl::GetShaderInfoLog(
                    shader_obj,
                    SHADER_INFOLOG_LEN as i32,
                    &mut log_string_len,
                    SHADER_INFOLOG_BYTES.as_mut_ptr(),
                );
            }

            let log_contents = unsafe { std::ffi::CStr::from_ptr(SHADER_INFOLOG_BYTES.as_ptr()) }
                .to_string_lossy();

            let indexed_source = {
                let mut out = String::with_capacity(source.len());
                for (i, line) in source.lines().enumerate() {
                    out.push_str("#");
                    out.push_str(&(i + 1).to_string());
                    out.push_str("==");
                    out.push_str(line);
                    out.push_str("\n");
                }
                out
            };

            tracing::info!(
                "Failed to compile {} shader (handle={}) from source:\n{}
                \n\nShader source:\n{indexed_source}",
                shader_kind,
                shader_obj,
                log_contents
            );

            unsafe {
                janus::gl::DeleteShader(shader_obj);
            }

            return Err(log_contents);
        }
    }

    Ok(ShaderUnit {
        kind: shader_kind,
        shader_obj,
    })
}

pub fn attach_shader_units(shader: &impl ShaderProgram, units: &[ShaderUnit]) {
    let program = shader.shader_program();
    units
        .iter()
        .for_each(|&ShaderUnit { shader_obj, .. }| unsafe {
            janus::gl::AttachShader(program, shader_obj);
        });
}

pub fn link_shader_program(shader: &impl ShaderProgram) {
    let program = shader.shader_program();
    unsafe {
        janus::gl::LinkProgram(program);
        janus::gl::ValidateProgram(program);
    }
}

pub fn delete_shader_units(units: &mut [ShaderUnit]) {
    units.iter_mut().for_each(|ShaderUnit { shader_obj, .. }| {
        unsafe {
            janus::gl::DeleteShader(*shader_obj);
        }
        *shader_obj = 0;
    });
}

pub trait WriteValue {
    fn write_value(&self, to: &mut impl std::fmt::Write) -> std::fmt::Result;
}

impl WriteValue for data::IndirectIndex {
    fn write_value(&self, to: &mut impl std::fmt::Write) -> std::fmt::Result {
        write!(to, "IndirectIndex({}, {})", self.index, self.generation)
    }
}

impl WriteValue for data::DirectIndex {
    fn write_value(&self, to: &mut impl std::fmt::Write) -> std::fmt::Result {
        write!(to, "DirectIndex({}, {})", self.index, self.generation)
    }
}

impl<T: WriteValue, const N: usize> WriteValue for [T; N] {
    fn write_value(&self, to: &mut impl std::fmt::Write) -> std::fmt::Result {
        write!(to, "{{")?;
        for (i, v) in self.iter().enumerate() {
            if i != 0 {
                write!(to, ", ")?;
            }
            v.write_value(to)?;
        }
        write!(to, "}}")?;

        Ok(())
    }
}

pub trait Inject {
    fn inject_shader(&self, to: &mut impl std::fmt::Write) -> std::fmt::Result;
}

pub trait ShaderHeader: Inject {}

pub trait ShaderBody: Inject {}

#[derive(Clone, Debug)]
pub struct Constant<T: Clone + Copy + WriteValue> {
    name: &'static str,
    value: T,
}

impl<T: Clone + Copy + WriteValue> Constant<T> {
    pub const fn new(name: &'static str, value: T) -> Self {
        Self { name, value }
    }

    pub const fn name(&self) -> &str {
        &self.name
    }

    pub const fn value(&self) -> T {
        self.value
    }
}

#[derive(Clone, Copy, PartialEq, PartialOrd, Eq, Ord, Hash, Default, Debug)]
pub struct UniformLocation(pub i32);

impl std::fmt::Display for UniformLocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl UniformLocation {
    pub fn get(&self) -> i32 {
        self.0
    }
}

impl std::ops::Deref for UniformLocation {
    type Target = i32;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug)]
pub struct ShaderComposer {
    version: ShadingVersion,
    header: String,
    uniforms_section: String,
    body: String,
    source: String,
}

impl ShaderComposer {
    pub fn new(version: ShadingVersion) -> Self {
        Self {
            version,
            header: String::new(),
            uniforms_section: String::new(),
            body: String::new(),
            source: String::new(),
        }
    }

    pub fn copy_from(&mut self, other: &ShaderComposer) {
        self.header = format!("{}{}", other.header, self.header);
        self.uniforms_section = format!("{}{}", other.uniforms_section, self.uniforms_section);
        self.body = format!("{}{}", other.body, self.body);
    }

    pub fn version(&self) -> ShadingVersion {
        self.version
    }

    pub fn header(&self) -> &str {
        &self.header
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Inject shader SSBO declarations, struct type declarations, and
    /// attributes.
    pub fn inject_header(&mut self, header: &impl ShaderHeader) -> std::fmt::Result {
        header.inject_shader(&mut self.header)
    }

    /// Inject shader utility (or "library") source code, available for use in
    /// the shader's main function.
    pub fn inject_body(&mut self, body: &impl ShaderBody) -> std::fmt::Result {
        body.inject_shader(&mut self.body)
    }

    /// Set the shader's main function contents.
    pub fn set_source(&mut self, source: String) {
        self.source = source;
    }

    /// Add a constant variable to the shader's header.
    ///
    /// Compatible with Rust types. See [`Constant`].
    pub fn add_constant<T: WriteValue + Clone + Copy + GlslType>(
        &mut self,
        constant: &Constant<T>,
    ) {
        let glsl = constant.to_glsl_alloc();
        self.header += &glsl;
        self.header += "\n";
    }

    /// Add a uniform declaration to the shader's body.
    pub fn add_uniform(&mut self, uniform: GlslUniform) -> std::fmt::Result {
        uniform.inject_shader(&mut self.uniforms_section)
    }

    pub fn build(self) -> String {
        format!(
            "{}\n{}{}{}{}",
            self.version, self.header, self.uniforms_section, self.body, self.source
        )
    }
}

pub fn unbind() {
    unsafe {
        gl::UseProgram(0);
    }
}

pub trait ShaderProgram: janus::GpuResource {
    fn shader_program(&self) -> u32 {
        self.resource_id()
    }

    fn bind(&self) {
        unsafe {
            gl::UseProgram(self.shader_program());
        }
    }

    fn unbind() {
        self::unbind();
    }

    fn find_uniform_location(&self, uniform_name: &str) -> UniformLocation {
        let program = self.shader_program();
        let c_string = std::ffi::CString::from_str(uniform_name).unwrap();
        let location = unsafe { janus::gl::GetUniformLocation(program, c_string.as_ptr()) };
        UniformLocation(location)
    }
}

pub trait Shader: ShaderProgram + std::fmt::Debug {
    fn handle(&self) -> &ShaderHandle;
}

pub trait ComputeShader: ShaderProgram + std::fmt::Debug {
    fn compute_handle(&self) -> &ComputeShaderHandle;
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ShaderHandle {
    pub program: u32,
}
impl janus::GpuResource for ShaderHandle {
    fn resource_id(&self) -> u32 {
        self.program
    }
}
impl ShaderProgram for ShaderHandle {}
impl ShaderHandle {
    pub const fn view(&self) -> ShaderHandleView {
        ShaderHandleView {
            program: self.program,
        }
    }
}
impl Drop for ShaderHandle {
    fn drop(&mut self) {
        if self.program == 0 {
            return;
        }
        unsafe { gl::DeleteProgram(self.program) }
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ComputeShaderHandle {
    inner: ShaderHandle,
}
impl ComputeShaderHandle {
    pub const fn new(handle: ShaderHandle) -> Self {
        Self { inner: handle }
    }

    pub fn dispatch_compute(&self, workgroups: [u32; 3]) {
        unsafe {
            janus::gl::DispatchCompute(workgroups[0], workgroups[1], workgroups[2]);
        }
    }

    pub const fn inner_handle(&self) -> &ShaderHandle {
        &self.inner
    }

    pub const fn view(&self) -> ComputeShaderHandleView {
        ComputeShaderHandleView {
            inner: self.inner.view(),
        }
    }
}
impl janus::GpuResource for ComputeShaderHandle {
    fn resource_id(&self) -> u32 {
        self.inner.program
    }
}
impl ShaderProgram for ComputeShaderHandle {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShaderHandleView {
    program: u32,
}
impl janus::GpuResource for ShaderHandleView {
    fn resource_id(&self) -> u32 {
        self.program
    }
}
impl ShaderProgram for ShaderHandleView {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComputeShaderHandleView {
    inner: ShaderHandleView,
}
impl ComputeShaderHandleView {
    pub fn dispatch_compute(&self, workgroups: [u32; 3]) {
        unsafe {
            janus::gl::DispatchCompute(workgroups[0], workgroups[1], workgroups[2]);
        }
    }

    pub const fn inner_view(&self) -> ShaderHandleView {
        self.inner
    }
}
impl janus::GpuResource for ComputeShaderHandleView {
    fn resource_id(&self) -> u32 {
        self.inner.program
    }
}
impl ShaderProgram for ComputeShaderHandleView {}

/// Compose a complete shader program pass from just one macro invocation.
///
/// The macro presents two sections:
/// * The `common` shader information
/// * The specific information and `main()` source for each shader.
///
/// The `common` and specific shader information must be provided in the given
/// order:
/// 1. Attributes (`attribs`), valid only for specific shader information.
///    See [`crate::shader_glsl_attribs`].
/// 2. Uniforms (`uniform`), with the `length N, shader_name: shader_type => RustType;`
///    syntax.
/// 3. Samplers (`sampler`), with a `on N (, for LEN)? => sampler_name : samplerType`
///    definition syntax. The part denoted by `?` is optional.
///    Sampler binding conflicts are evaluated at runtime during shader
///    compilation.
/// 4. Custom types (`type`), to define custom types to be used in uniforms,
///    SSBO's, etc. See [`crate::shader_glsl_struct`].
/// 5. Shader Storage Buffer Objects (`ssbo`), to define SSBO binding points
///    and types. See [`crate::shader_glsl_ssbo`].
/// 6. Constants (`const`), to define constant variables directly form Rust
///    source doe. See [`crate::shader::Constant`].
/// 7. Shader variants (`variants`), to define alternative variants of this
///    shader, allowing for dynamic shader source pre-processing. This is only
///    allowed in the `common` section.
/// 8. Utility/library functions (`lib`), to define utility or auxiliary shader
///    functions with a custom syntax. See [`crate::shader::shader_glsl_lib`].
///    Can also be selected dynamically depending on the selected shader
///    variant with the `>VARIANT_PATTERN => `expr` syntax.
#[macro_export]
macro_rules! shader_glsl {
    (
        struct $name:ident > [$ver:expr] {
            common {
                $(uniform {
                    $(on $c_u_idx:expr $(, for $c_u_len:expr)? => $c_u_gl_name:ident: $c_u_gl_type:ident from $c_u_r_type:ty;)+
                };)?
                $(sampler {
                    $(on $cs_idx:expr $(, for $cs_len:expr)? => $cus_name:ident : $c_sampler_type:ident ; )+
                };)?
                $(type {
                    $(
                        $c_type_glsl:expr
                    )+
                };)?
                $(ssbo {
                    $(
                        $c_ssbo_glsl:expr
                    )+
                };)?
                $(const {
                    $(
                        $c_const_a:expr
                    )+
                };)?
                $(variants {
                    $($var_name:ident;)+
                };)?
                $(lib {
                    $(
                        $c_lib:expr;
                    )*
                    $(
                        >$c_var_match:ident => $vc_lib:expr;
                    )*
                };)?
            };

            $(
                unit $kind:expr => [
                    $(attribs {
                        $(
                            $attrib_glsl:expr
                        )+
                    };)?
                    $(uniform {
                        $(on $u_idx:expr $(, for $u_len:expr)? => $u_gl_name:ident: $u_gl_type:ident from $u_r_type:ty;)+
                    };)?
                    $(sampler {
                        $(on $s_idx:expr $(, for $s_len:expr)? => $us_name:ident : $sampler_type:ident ; )+
                    };)?
                    $(type {
                        $(
                            $type_glsl:expr
                        )+
                    };)?
                    $(ssbo {
                        $(
                            $ssbo_glsl:expr
                        )+
                    };)?
                    $(const {
                        $(
                            $const_a:expr
                        )+
                    };)?
                    $(lib {
                        $(
                            $lib:expr;
                        )*
                        $(
                            >$var_match:ident => $v_lib:expr;
                        )*
                    };)?

                    src() {
                        $($tokens:tt)*
                    }
                ];
            )+
        }
    ) => {
        paste::paste! {
            #[derive(Debug, PartialEq, Eq, Hash, Default, Clone, Copy)]
            pub enum [< Shader $name Variants >] {
                #[default]
                Default,
                $($($var_name,)+)?
            }
            impl std::fmt::Display for [< Shader $name Variants >] {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    use [< Shader $name Variants >]::*;
                    match self {
                        Default => write!(f, "default"),
                        $($(
                            $var_name => write!(f, "{}", stringify!([< $var_name:lower >])),
                        )+)?
                    }
                }
            }
            impl $crate::shader::source::VarShader for [< Shader $name Variants >] {}
            $crate::impl_variant_count!([< Shader $name Variants >] {
                Default,
                $($($var_name,)+)?
            });

            #[derive(Debug, PartialEq, Eq, Hash, Default)]
            pub struct [< Shader $name >] {
                handle: $crate::shader::ShaderHandle,

                $(
                    $(
                        [< location_ $c_u_gl_name _ $c_u_gl_type >]: $crate::shader::UniformLocation,
                    )+
                )?
                $(
                    $(
                        $(
                            [< location_ $u_gl_name _ $u_gl_type >]: $crate::shader::UniformLocation,
                        )+
                    )?
                )+
            }
            impl janus::GpuResource for [< Shader $name >] {
                fn resource_id(&self) -> u32 {
                    self.handle.program
                }
            }
            impl $crate::shader::ShaderProgram for [< Shader $name >] {}
            impl $crate::shader::Shader for [< Shader $name >] {
                fn handle(&self) -> &$crate::shader::ShaderHandle {
                    &self.handle
                }
            }
            impl [< Shader $name >] {
                pub const HASHED_NAME: u64 = janus::hash_string(stringify!($name)).as_u64();

                pub fn bind(&self) {
                    $crate::shader::ShaderProgram::bind(&self.handle);
                }

                pub fn unbind(&self) {
                    $crate::shader::unbind();
                }

                pub const fn handle(&self) -> &$crate::shader::ShaderHandle {
                    &self.handle
                }

                pub fn handle_owned(self) -> $crate::shader::ShaderHandle {
                    self.handle
                }


                /// Writes the shader's full composed GLSL source to a file.
                ///
                /// The output path is:
                /// `target/shaders/glsl/[hashed-name]-default.[shader-type]`
                ///
                /// The `hashed_name` is hashed using the `fnv1a` algorithm
                /// with `janus::hash_string`.
                ///
                /// Also writes the hashed glsl contents at:
                /// `target/shaders/glsl/hash.[hashed-name]-default.[shader-type]`
                ///
                /// The glsl contents are hashed using Rust's `DefaultHasher`,
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn save_sources() {
                    Self::save_sources_variant(std::default::Default::default())
                }

                /// Writes the shader's full composed GLSL source to a file.
                ///
                /// The output path is:
                /// `target/shaders/glsl/[hashed-name]-[variant].[shader-type]`
                ///
                /// The `hashed_name` is hashed using the `fnv1a` algorithm
                /// with `janus::hash_string`.
                ///
                /// Also writes the hashed glsl contents at:
                /// `target/shaders/glsl/hash.[hashed-name]-[variant].[shader-type]`
                ///
                /// The glsl contents are hashed using Rust's [`DefaultHasher`],
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn save_sources_variant(variant: [< Shader $name Variants >]) {
                    const OUT_PATH: &str = $crate::shader::SHADER_SOURCE_OUTPUT;
                    let _ = std::fs::create_dir_all(OUT_PATH);

                    let sources = Self::build_sources_variant(variant);

                    use std::hash::{Hash, Hasher};
                    for (kind, src) in sources {
                        let ext = kind.as_str();

                        let mut hasher = std::hash::DefaultHasher::new();
                        src.hash(&mut hasher);
                        let _ = std::fs::write(
                            format!(
                                "{OUT_PATH}/hash.{:#x}-{variant}.{ext}",
                                Self::HASHED_NAME
                            ),
                            format!("{}", hasher.finish())
                        );

                        let _ = std::fs::write(
                            format!(
                                "{OUT_PATH}/{:#x}-{variant}.{ext}",
                                Self::HASHED_NAME
                            ),
                            src
                        );
                    }
                }

                /// Hash the shader's glsl source contents.
                ///
                /// The glsl contents are hashed using Rust's [`DefaultHasher`],
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn hash_sources() -> Vec<($crate::shader::ShaderKind, u64)> {
                    Self::hash_sources_variant(std::default::Default::default())
                }

                /// Hash the shader's glsl source contents.
                ///
                /// The glsl contents are hashed using Rust's [`DefaultHasher`],
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn hash_sources_variant(variant: [< Shader $name Variants >]) -> Vec<($crate::shader::ShaderKind, u64)> {
                    let mut units = Vec::new();

                    let sources = Self::build_sources_variant(variant);
                    use std::hash::{Hash, Hasher};

                    for (kind, src) in sources {
                        let mut hasher = std::hash::DefaultHasher::new();
                        src.hash(&mut hasher);
                        units.push((kind, hasher.finish()));
                    }

                    units
                }

                pub unsafe fn from_spirv(spirv_sources: &[($crate::shader::ShaderKind, &[u8])]) -> Self {
                    tracing::info!("Compiling {} shader from SPIR-V source...", stringify!($name));
                    let mut units = Vec::new();
                    for (kind, src) in spirv_sources {
                        let shader_unit = $crate::shader::compile_shader_unit_spirv(src, *kind)
                            .expect("failed to compile shader from spir-v source: see logs for details.");
                        units.push(shader_unit);
                    }
                    let handle = $crate::shader::generate_blank();
                    $crate::shader::attach_shader_units(&handle, &units);
                    $crate::shader::link_shader_program(&handle);
                    $crate::shader::delete_shader_units(&mut units);

                    $(
                        $(
                            let [< location_ $c_u_gl_name _ $c_u_gl_type >] = $crate::shader::UniformLocation($c_u_idx);
                        )+
                    )?
                    $(
                        $(
                            $(
                                let [< location_ $u_gl_name _ $u_gl_type >] = $crate::shader::UniformLocation($u_idx);
                            )+
                        )?
                    )+

                    Self {
                        handle,

                        $(
                            $(
                                [< location_ $c_u_gl_name _ $c_u_gl_type >],
                            )+
                        )?
                        $(
                            $(
                                $(
                                    [< location_ $u_gl_name _ $u_gl_type >],
                                )+
                            )?
                        )+
                    }
                }

                pub fn build_sources() -> Vec<($crate::shader::ShaderKind, String)> {
                    Self::build_sources_variant(std::default::Default::default())
                }

                pub fn build_sources_variant(
                    variant: [< Shader $name Variants >]
                ) -> Vec<($crate::shader::ShaderKind, String)> {
                    let mut sources = Vec::new();

                    let version = $crate::shader::ShadingVersion::core($ver);

                    let mut common_uloc_base = 0;

                    let common = {
                        let mut composer = $crate::shader::ShaderComposer::new(version);
                        $(
                            $(
                                let u = $crate::shader_glsl_internal_uniform!(
                                    on $c_u_idx $(, for $c_u_len)? => $c_u_gl_name : $c_u_gl_type ; common_uloc_base
                                );
                                let _ = composer.add_uniform(u);
                            )+
                        )?
                        $(
                            let mut unit_offset = 0;
                            $(
                                let u = $crate::shader_glsl_internal_sampler!(
                                    on $cs_idx $(, for $cs_len)? => $cus_name : $csampler_type ; unit_offset
                                );
                                let _ = composer.add_uniform(u);
                            )+
                        )?
                        $(
                            $(
                                let _ = composer.inject_header(&$c_type_glsl);
                            )+
                        )?
                        $(
                            $(
                                let _ = composer.inject_header(&$c_ssbo_glsl);
                            )+
                        )?
                        $(
                            $(
                                let _ = composer.add_constant(&$c_const_a);
                            )+
                        )?
                        $(
                            $(
                                let _ = composer.inject_body(&$c_lib);
                            )*
                            $(
                                if variant == [< Shader $name Variants >] ::$c_var_match {
                                    let _ = composer.inject_body(&$vc_lib);
                                }
                            )*
                        )?

                        composer
                    };

                    $(
                        let mut composer = $crate::shader::ShaderComposer::new(version);
                        $(
                            $(
                                let _ = composer.inject_header(&$attrib_glsl);
                            )+
                        )?
                        $(
                            let mut uloc_base = common_uloc_base;
                            $(
                                let u = $crate::shader_glsl_internal_uniform!(
                                    on $u_idx $(, for $u_len)? => $u_gl_name : $u_gl_type ; uloc_base
                                );
                                let _ = composer.add_uniform(u);
                            )+
                        )?
                        $(
                            let mut unit_offset = 0;
                            $(
                                let u = $crate::shader_glsl_internal_sampler!(
                                    on $s_idx $(, for $s_len)? => $us_name : $sampler_type ; unit_offset
                                );
                                let _ = composer.add_uniform(u);
                            )+
                        )?
                        $(
                            $(
                                let _ = composer.inject_header(&$type_glsl);
                            )+
                        )?
                        $(
                            $(
                                let _ = composer.inject_header(&$ssbo_glsl);
                            )+
                        )?
                        $(
                            $(
                                let _ = composer.add_constant(&$const_a);
                            )+
                        )?
                        $(
                            $(
                                let _ = composer.inject_body(&$lib);
                            )*
                            $(
                                if variant == [< Shader $name Variants >] ::$var_match {
                                    let _ = composer.inject_body(&$v_lib);
                                }
                            )*
                        )?
                        composer.copy_from(&common);

                        let source = {
                            let tree = $crate::shader_source! {
                                [< Shader $name Variants >],
                                $($tokens)*
                            };
                            tree.build(variant)
                        };
                        composer.set_source(source);

                        sources.push(($kind, composer.build()));
                    )+

                    sources
                }

                $(
                    $(
                        $crate::shader_glsl_build_uniform_interface! {
                            $c_u_gl_name: $(for $c_u_len,)? $c_u_gl_type => $c_u_r_type
                        }
                    )+
                )?
                $(
                    $(
                        $(
                            $crate::shader_glsl_build_uniform_interface! {
                                $u_gl_name: $(for $u_len,)? $u_gl_type => $u_r_type
                            }
                        )+
                    )?
                )+

                pub fn new_compiled() -> Self {
                    Self::new_compiled_variant(std::default::Default::default())
                }

                pub fn new_compiled_variant(variant: [< Shader $name Variants >]) -> Self {
                    tracing::info!("Building & compiling shader: {} (variant={variant})", stringify!($name));

                    let mut units = Vec::new();

                    {
                        let version = $crate::shader::ShadingVersion::core($ver);

                        let mut common_uloc_base = 0;

                        let common = {
                            let mut composer = $crate::shader::ShaderComposer::new(version);
                            $(
                                $(
                                    let u = $crate::shader_glsl_internal_uniform!(
                                        on $c_u_idx $(, for $c_u_len)? => $c_u_gl_name : $c_u_gl_type ; common_uloc_base
                                    );
                                    let _ = composer.add_uniform(u);
                                )+
                            )?
                            $(
                                let mut unit_offset = 0;
                                $(
                                    let u = $crate::shader_glsl_internal_sampler!(
                                        on $cs_idx $(, for $cs_len)? => $cus_name : $csampler_type ; unit_offset
                                    );
                                    let _ = composer.add_uniform(u);
                                )+
                            )?
                            $(
                                $(
                                    let _ = composer.inject_header(&$c_type_glsl);
                                )+
                            )?
                            $(
                                $(
                                    let _ = composer.inject_header(&$c_ssbo_glsl);
                                )+
                            )?
                            $(
                                $(
                                    let _ = composer.add_constant(&$c_const_a);
                                )+
                            )?
                            $(
                                $(
                                    let _ = composer.inject_body(&$c_lib);
                                )+
                                $(
                                    if variant == $c_var_match {
                                        let _ = composer.inject_body(&$cv_lib);
                                    }
                                )*
                            )?

                            composer
                        };

                        $(
                            let composer = {
                                let mut composer = $crate::shader::ShaderComposer::new(version);
                                $(
                                    $(
                                        let _ = composer.inject_header(&$attrib_glsl);
                                    )+
                                )?
                                $(
                                    let mut loc_base = common_uloc_base;
                                    $(
                                        let u = $crate::shader_glsl_internal_uniform!(
                                            on $u_idx $(, for $u_len)? => $u_gl_name : $u_gl_type ; loc_base
                                        );
                                        let _ = composer.add_uniform(u);
                                    )+
                                )?
                                $(
                                    let mut unit_offset = 0;
                                    $(
                                        let u = $crate::shader_glsl_internal_sampler!(
                                            on $s_idx $(, for $s_len)? => $us_name : $sampler_type ; unit_offset
                                        );
                                        let _ = composer.add_uniform(u);
                                    )+
                                )?
                                $(
                                    $(
                                        let _ = composer.inject_header(&$type_glsl);
                                    )+
                                )?
                                $(
                                    $(
                                        let _ = composer.inject_header(&$ssbo_glsl);
                                    )+
                                )?
                                $(
                                    $(
                                        let _ = composer.add_constant(&$const_a);
                                    )+
                                )?
                                $(
                                    $(
                                        let _ = composer.inject_body(&$lib);
                                    )+
                                    $(
                                        if variant == $var_match {
                                            let _ = composer.inject_body(&$v_lib);
                                        }
                                    )*
                                )?
                                composer.copy_from(&common);

                                let source = {
                                    let tree = $crate::shader_source! {
                                        [< Shader $name Variants >],
                                        $($tokens)*
                                    };
                                    tree.build(variant)
                                };
                                composer.set_source(source);

                                composer
                            };

                            let full_source = composer.build();
                            let shader_unit = $crate::shader::compile_shader_unit(&full_source, $kind)
                                .expect(concat!("failed to compile ", stringify!($kind), " shader: see logs for details."));

                            units.push(shader_unit);
                        )+
                    }

                    let handle = $crate::shader::generate_blank();
                    $crate::shader::attach_shader_units(&handle, &units);
                    $crate::shader::link_shader_program(&handle);
                    $crate::shader::delete_shader_units(&mut units);

                    $(
                        $(
                            let [< location_ $c_u_gl_name _ $c_u_gl_type >] = $crate::shader::UniformLocation($c_u_idx);
                        )+
                    )?
                    $(
                        $(
                            $(
                                let [< location_ $u_gl_name _ $u_gl_type >] = $crate::shader::UniformLocation($u_idx);
                            )+
                        )?
                    )+

                    Self {
                        handle,

                        $(
                            $(
                                [< location_ $c_u_gl_name _ $c_u_gl_type >],
                            )+
                        )?
                        $(
                            $(
                                $(
                                    [< location_ $u_gl_name _ $u_gl_type >],
                                )+
                            )?
                        )+
                    }
                }
            }
        }
    };
}

/// Compose a stand-alone compute shader.
///
/// The macro syntax is just like [`crate::shader_glsl`], with the exception of
/// the `common` and `attribs` sections.
///
/// This macro also features a non-optional `workgroup` section, to define the
/// compute shader's local workgroup size with the `[x, y, z]` syntax.
///
/// The `workgroup` section must be defined before all other sections. The
/// order for all other standard shader sections is the same as defined in
/// [`crate::shader_glsl`].
#[macro_export]
macro_rules! shader_glsl_compute {
    (
        struct $name:ident > [$ver:expr] {
            workgroup [$wg_x:expr, $wg_y:expr, $wg_z:expr];

            $(uniform {
                $(on $u_idx:expr $(, for $u_len:expr)? => $u_gl_name:ident: $u_gl_type:ident from $u_r_type:ty;)+
            };)?
            $(sampler {
                $(on $s_idx:expr $(, for $s_len:expr)? => $us_name:ident : $sampler_type:ident ; )+
            };)?
            $(image {
                $(on $idx:expr $(, for $len:expr)? => $ui_name:ident : $image_type:ident as $format:ident $($m:ident)* ; )+
            };)?
            $(type {
                $(
                    $type_glsl:expr
                )+
            };)?
            $(ssbo {
                $(
                    $ssbo_glsl:expr
                )+
            };)?
            $(const {
                $(
                    $const_a:expr
                )+
            };)?
            $(variants {
                $($var_name:ident;)+
            };)?
            $(lib {
                $(
                    $lib:expr;
                )*
                $(
                    >$var_match:ident => $v_lib:expr;
                )*
            };)?
            $(share {
                $($share_t:ident $share_n:ident $([$arr_c:expr])* ;)*
            };)?

            src() {
                $($tokens:tt)*
            }
        }
    ) => {
        paste::paste! {
            #[derive(Debug, PartialEq, Eq, Hash, Default, Clone, Copy)]
            pub enum [< ComputeShader $name Variants >] {
                #[default]
                Default,
                $($($var_name,)+)?
            }
            impl std::fmt::Display for [< ComputeShader $name Variants >] {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    use [< ComputeShader $name Variants >]::*;
                    match self {
                        Default => write!(f, "default"),
                        $($(
                            $var_name => write!(f, "{}", stringify!([< $var_name:lower >])),
                        )+)?
                    }
                }
            }
            impl $crate::shader::source::VarShader for [< ComputeShader $name Variants >] {}
            $crate::impl_variant_count!([< ComputeShader $name Variants >] {
                Default,
                $($($var_name,)+)?
            });

            #[derive(Debug, Default)]
            pub struct [< ComputeShader $name >] {
                handle: $crate::shader::ComputeShaderHandle,

                $(
                    $(
                        [< location_ $u_gl_name _ $u_gl_type >]: $crate::shader::UniformLocation,
                    )+
                )?
            }
            impl janus::GpuResource for [< ComputeShader $name >] {
                fn resource_id(&self) -> u32 {
                    self.handle.inner_handle().program
                }
            }
            impl $crate::shader::ShaderProgram for [< ComputeShader $name >] {}
            impl $crate::shader::Shader for [< ComputeShader $name >] {
                fn handle(&self) -> &$crate::shader::ShaderHandle {
                    self.handle.inner_handle()
                }
            }
            impl $crate::shader::ComputeShader for [< ComputeShader $name >] {
                fn compute_handle(&self) -> &$crate::shader::ComputeShaderHandle {
                    &self.handle
                }
            }
            impl [< ComputeShader $name >] {
                pub const HASHED_NAME: u64 = janus::hash_string(stringify!($name)).as_u64();

                pub fn bind(&self) {
                    $crate::shader::ShaderProgram::bind(&self.handle);
                }

                pub fn unbind(&self) {
                    $crate::shader::unbind();
                }

                pub fn dispatch(&self, workgroups: [u32; 3]) {
                    self.handle.dispatch_compute(workgroups);
                }

                pub const fn handle(&self) -> &$crate::shader::ShaderHandle {
                    self.handle.inner_handle()
                }

                pub const fn compute_handle(&self) -> &$crate::shader::ComputeShaderHandle {
                    &self.handle
                }

                pub fn compute_handle_owned(self) -> $crate::shader::ComputeShaderHandle {
                    self.handle
                }

                /// Hash the shader's glsl source contents.
                ///
                /// The glsl contents are hashed using Rust's [`DefaultHasher`],
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn hash_sources() -> u64 {
                    Self::hash_sources_variant(std::default::Default::default())
                }

                /// Hash the shader's glsl source contents.
                ///
                /// The glsl contents are hashed using Rust's [`DefaultHasher`],
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn hash_sources_variant(variant: [< ComputeShader $name Variants >]) -> u64 {
                    use std::hash::{Hash, Hasher};
                    let source = Self::build_sources_variant(variant);
                    let mut hasher = std::hash::DefaultHasher::new();
                    source.hash(&mut hasher);
                    hasher.finish()
                }

                /// Writes the shader's full composed GLSL source to a file.
                ///
                /// The output path is:
                /// `target/shaders/glsl/[hashed-name]-default.comp`
                ///
                /// The `hashed_name` is hashed using the `fnv1a` algorithm
                /// with `janus::hash_string`.
                ///
                /// Also writes the hashed glsl contents at:
                /// `target/shaders/glsl/hash.[hashed-name]-default.comp`
                ///
                /// The glsl contents are hashed using Rust's `DefaultHasher`,
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn save_sources() {
                    Self::save_sources_variant(std::default::Default::default())
                }

                /// Writes the shader's full composed GLSL source to a file.
                ///
                /// The output path is:
                /// `target/shaders/glsl/[hashed-name]-default.comp`
                ///
                /// The `hashed_name` is hashed using the `fnv1a` algorithm
                /// with `janus::hash_string`.
                ///
                /// Also writes the hashed glsl contents at:
                /// `target/shaders/glsl/hash.[hashed-name]-default.comp`
                ///
                /// The glsl contents are hashed using Rust's `DefaultHasher`,
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn save_sources_with<F: FnOnce(&mut String)>(op: F) {
                    Self::save_sources_variant_with(std::default::Default::default(), op)
                }

                /// Writes the shader's full composed GLSL source to a file.
                ///
                /// The output path is:
                /// `target/shaders/glsl/[hashed-name]-[variant].comp`
                ///
                /// The `hashed_name` is hashed using the `fnv1a` algorithm
                /// with `janus::hash_string`.
                ///
                /// Also writes the hashed glsl contents at:
                /// `target/shaders/glsl/hash.[hashed-name]-[variant].comp`
                ///
                /// The glsl contents are hashed using Rust's `DefaultHasher`,
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn save_sources_variant(variant: [< ComputeShader $name Variants >]) {
                    Self::save_sources_variant_with(variant, |_| {});
                }

                /// Writes the shader's full composed GLSL source to a file.
                ///
                /// The output path is:
                /// `target/shaders/glsl/[hashed-name]-[variant].comp`
                ///
                /// The `hashed_name` is hashed using the `fnv1a` algorithm
                /// with `janus::hash_string`.
                ///
                /// Also writes the hashed glsl contents at:
                /// `target/shaders/glsl/hash.[hashed-name]-[variant].comp`
                ///
                /// The glsl contents are hashed using Rust's `DefaultHasher`,
                /// which does not specify its internal algorithm.
                ///
                /// [`DefaultHasher`]: std::hash::DefaultHasher
                pub fn save_sources_variant_with<F: FnOnce(&mut String)>(variant: [< ComputeShader $name Variants >], op: F) {
                    const OUT_PATH: &str = $crate::shader::SHADER_SOURCE_OUTPUT;
                    let _ = std::fs::create_dir_all(OUT_PATH);

                    let mut source = Self::build_sources_variant(variant);
                    op(&mut source);

                    use std::hash::{Hash, Hasher};
                    let mut hasher = std::hash::DefaultHasher::new();
                    source.hash(&mut hasher);
                    let _ = std::fs::write(
                        format!(
                            "{OUT_PATH}/hash.{:#x}-{variant}.comp",
                            Self::HASHED_NAME
                        ),
                        format!("{}", hasher.finish())
                    );

                    let _ = std::fs::write(
                        format!(
                            "{OUT_PATH}/{:#x}-{variant}.comp",
                            Self::HASHED_NAME
                        ),
                        source
                    );
                }

                pub fn build_sources() -> String {
                    Self::build_sources_variant(std::default::Default::default())
                }

                pub fn build_sources_variant(variant: [< ComputeShader $name Variants >]) -> String {
                    let version = $crate::shader::ShadingVersion::core($ver);

                    let mut composer = $crate::shader::ShaderComposer::new(version);
                    {
                        const WORK_GROUP_GLSL: &str = concat!(
                            "layout(local_size_x = ", $wg_x,
                            ", local_size_y = ", $wg_y,
                            ", local_size_z = ", $wg_z, ") in;\n"
                        );
                        let _ = composer.inject_header(&$crate::shader::glsl::GlslWorkGroupSize::new(WORK_GROUP_GLSL));
                    }

                    $(
                        let mut uloc_base = 0;
                        $(
                            let u = $crate::shader_glsl_internal_uniform!(
                                on $u_idx $(, for $u_len)? => $u_gl_name : $u_gl_type ; uloc_base
                            );
                            let _ = composer.add_uniform(u);
                        )+
                    )?
                    $(
                        let mut unit_offset = 0;
                        $(
                            let u = $crate::shader_glsl_internal_sampler!(
                                on $s_idx $(, for $s_len)? => $us_name : $sampler_type ; unit_offset
                            );
                            let _ = composer.add_uniform(u);
                        )+
                    )?
                    $(
                        $(
                            let u = $crate::shader_glsl_internal_image!(
                                on $idx $(, for $len)? => $ui_name : $image_type as $format $($m)*
                            );
                            let _ = composer.add_uniform(u);
                        )+
                    )?
                    $(
                        $(
                            let _ = composer.inject_header(&$type_glsl);
                        )+
                    )?
                    $(
                        $(
                            let _ = composer.inject_header(&$ssbo_glsl);
                        )+
                    )?
                    $(
                        $(
                            let _ = composer.add_constant(&$const_a);
                        )+
                    )?
                    $(
                        $(
                            let _ = composer.inject_header(
                                &$crate::shader::glsl::GlslSharedMemory::new(concat!(
                                    "shared ", stringify!($share_t), " ", stringify!($share_n),
                                    $("[", stringify!($arr_c), "]",)*
                                    ";"
                                ))
                            );
                        )*
                    )?
                    $(
                        $(
                            let _ = composer.inject_body(&$lib);
                        )*
                        $(
                            if variant == [< ComputeShader $name Variants >] ::$var_match {
                                let _ = composer.inject_body(&$v_lib);
                            }
                        )*
                    )?

                    let source = {
                        let tree = $crate::shader_source! {
                            [< ComputeShader $name Variants >],
                            $($tokens)*
                        };
                        tree.build(variant)
                    };
                    composer.set_source(source);

                    composer.build()
                }

                $(
                    $(
                        $crate::shader_glsl_build_uniform_interface! {
                            $u_gl_name: $(for $u_len,)? $u_gl_type => $u_r_type
                        }
                    )+
                )?

                pub fn new_compiled() -> Self {
                    Self::new_compiled_variant(std::default::Default::default())
                }

                pub fn new_compiled_with<F: FnOnce(&mut String)>(op: F) -> Self {
                    Self::new_compiled_variant_with(std::default::Default::default(), op)
                }

                pub fn new_compiled_variant(variant: [< ComputeShader $name Variants >]) -> Self {
                    Self::new_compiled_variant_with(variant, |_| {})
                }

                pub fn new_compiled_variant_with<F: FnOnce(&mut String)>(variant: [< ComputeShader $name Variants >], op: F) -> Self {
                    tracing::info!("Building & compiling compute shader: {} (variant={variant})", stringify!($name));

                    let version = $crate::shader::ShadingVersion::core($ver);

                    let mut composer = $crate::shader::ShaderComposer::new(version);

                    {
                        const WORK_GROUP_GLSL: &str = concat!(
                            "layout(local_size_x = ", $wg_x,
                            ", local_size_y = ", $wg_y,
                            ", local_size_z = ", $wg_z, ") in;\n"
                        );
                        let _ = composer.inject_header(&$crate::shader::glsl::GlslWorkGroupSize::new(WORK_GROUP_GLSL));
                    }

                    $(
                        let mut uloc_base = 0;
                        $(
                            let u = $crate::shader_glsl_internal_uniform!(
                                on $u_idx $(, for $u_len)? => $u_gl_name : $u_gl_type ; uloc_base
                            );
                            let _ = composer.add_uniform(u);
                        )+
                    )?
                    $(
                        let mut unit_offset = 0;
                        $(
                            let u = $crate::shader_glsl_internal_sampler!(
                                on $s_idx $(, for $s_len)? => $us_name : $sampler_type ; unit_offset
                            );
                            let _ = composer.add_uniform(u);
                        )+
                    )?
                    $(
                        $(
                            let u = $crate::shader_glsl_internal_image!(
                                on $idx $(, for $len)? => $ui_name : $image_type as $format $($m)*
                            );
                            let _ = composer.add_uniform(u);
                        )+
                    )?
                    $(
                        $(
                            let _ = composer.inject_header(&$type_glsl);
                        )+
                    )?
                    $(
                        $(
                            let _ = composer.inject_header(&$ssbo_glsl);
                        )+
                    )?
                    $(
                        $(
                            let _ = composer.add_constant(&$const_a);
                        )+
                    )?
                    $(
                        $(
                            let _ = composer.inject_header(
                                &$crate::shader::glsl::GlslSharedMemory::new(concat!(
                                    "shared ", stringify!($share_t), " ", stringify!($share_n),
                                    $("[", stringify!($arr_c), "]",)*
                                    ";"
                                ))
                            );
                        )*
                    )?
                    $(
                        $(
                            let _ = composer.inject_body(&$lib);
                        )+
                    )?

                    let source = {
                        let tree = $crate::shader_source! {
                            [< ComputeShader $name Variants >],
                            $($tokens)*
                        };
                        tree.build(variant)
                    };
                    composer.set_source(source);

                    let mut full_source = composer.build();
                    op(&mut full_source);
                    let shader_unit = $crate::shader::compile_shader_unit(&full_source, $crate::shader::ShaderKind::Compute)
                        .expect(concat!("failed to compile Compute shader: see logs for details."));

                    let handle = $crate::shader::ComputeShaderHandle::new($crate::shader::generate_blank());
                    $crate::shader::attach_shader_units(&handle, &[shader_unit]);
                    $crate::shader::link_shader_program(&handle);
                    $crate::shader::delete_shader_units(&mut [shader_unit]);

                    $(
                        $(
                            let [< location_ $u_gl_name _ $u_gl_type >] = $crate::shader::UniformLocation($u_idx);
                        )+
                    )?

                    Self {
                        handle,

                        $(
                            $(
                                [< location_ $u_gl_name _ $u_gl_type >],
                            )+
                        )?
                    }
                }

                pub unsafe fn from_spirv(spirv_source: &[u8]) -> Self {
                    tracing::info!("Compiling {} compute shader from SPIR-V source...", stringify!($name));
                    let shader_unit = $crate::shader::compile_shader_unit_spirv(spirv_source, $crate::shader::ShaderKind::Compute)
                        .expect("failed to compile Compute shader from spir-v source: see logs for details.");

                    let handle = $crate::shader::ComputeShaderHandle::new($crate::shader::generate_blank());
                    $crate::shader::attach_shader_units(&handle, &[shader_unit]);
                    $crate::shader::link_shader_program(&handle);
                    $crate::shader::delete_shader_units(&mut [shader_unit]);

                    $(
                        $(
                            let [< location_ $u_gl_name _ $u_gl_type >] = $crate::shader::UniformLocation($u_idx);
                        )+
                    )?

                    Self {
                        handle,
                        $(
                            $(
                                [< location_ $u_gl_name _ $u_gl_type >],
                            )+
                        )?
                    }
                }
            }
        }
    };
}

#[allow(unused)]
#[cfg(test)]
mod tests {
    use super::*;

    crate::shader_glsl_struct! {
        struct DirectIndex {
            handle: u32 => uint,
            generation: u32 => uint
        }
    }

    macro_rules! ssbo_binding {
        (POD_Positions) => {
            1
        };
        (IMap_Entity) => {
            2
        };
    }

    shader_glsl_compute! {
        struct Debug > [460] {
            workgroup [1, 1, 1];

            uniform {
                on 0 => projection : mat4 from glam::Mat4;
            };

            type {
                DirectIndexGlslStruct::as_definition()
            };

            ssbo {
                crate::shader_glsl_ssbo! {
                    buf POD_Positions => {
                        [dyn_array vec4: pod_positions]
                    }
                }

                crate::shader_glsl_ssbo! {
                    buf IMap_Entity => {
                        [dyn_array DirectIndex: imap_entity]
                    }
                }
            };

            variants {
                Other;
                Another;
            };

            lib {
                crate::shader_glsl_lib! {
                    float halve [ num: float ] => "
                        return num * 0.5;
                    "
                };

                >Other => crate::shader_glsl_lib! {
                    float halve [ num: float ] => "
                        return num * 0.5;
                    "
                };
            };

            src() {
                "//test";
                match {
                    _ => {
                        "//default";
                        match {
                            Other => "//other";
                            _ => "//default";
                    }};
                    Other | Another => {
                        "//other";
                        match {
                            _ => "//default";
                            Other => "//other";
                            Another => "//another";
                    }};
                }
            }
        }
    }

    use ShaderDebugVariants::*;
    shader_glsl! {
        struct Debug > [460] {
            common {
                uniform {
                    on 0 => projection : mat4 from glam::Mat4;
                };

                type {
                    DirectIndexGlslStruct::as_definition()
                };

                ssbo {
                    crate::shader_glsl_ssbo! {
                        buf POD_Positions => {
                            [dyn_array vec4: pod_positions]
                        }
                    }

                    crate::shader_glsl_ssbo! {
                        buf IMap_Entity => {
                            [dyn_array DirectIndex: imap_entity]
                        }
                    }
                };

                variants {
                    Other;
                    Another;
                };
            };

            unit ShaderKind::Vertex => [
                const {
                    Constant::new("FIXED_POS", 1.0)
                };

                src() {
                    "
                        //do cool stuff
                        gl_Position = vec4(FIXED_POS);";
                }
            ];

            unit ShaderKind::Pixel => [
                attribs {
                    crate::shader_glsl_attribs! {
                        output outColor: vec4;
                    }
                };

                uniform {
                    on 1 => view : mat4 from glam::Mat4;
                };

                lib {
                    crate::shader_glsl_lib! {
                        float halve [ num: float ] => "
                            return num * 0.5;
                        "
                    };

                    >Other => crate::shader_glsl_lib! {
                        float halve [ num: float ] => "
                            return num * 0.5;
                        "
                    };
                };

                src() {
                    "//test";
                    match {
                        _ => {
                            "//default";
                            match {
                                Other => "//other";
                                _ => "//default";
                        }};
                        Other | Another => {
                            "//other";
                            match {
                                _ => "//default";
                                Other => "//other";
                                Another => "//another";
                        }};
                    }
                }
            ];
        }
    }

    #[test]
    fn compose_full_shader() {
        let sources = ShaderDebug::build_sources();

        sources
            .iter()
            .enumerate()
            .for_each(|(i, (_kind, src))| println!("N={i}\n{src}\n\n\n\n\n"));

        const S0: &str = indoc::indoc! { "# version 460 core

            struct DirectIndex {
              uint handle;
              uint generation;
            };

            layout(std430, binding = 1) buffer POD_Positions
            {
                vec4 pod_positions[];
            };

            layout(std430, binding = 2) buffer IMap_Entity
            {
                DirectIndex imap_entity[];
            };

            const float FIXED_POS = 1.000;

            layout(location = 0) uniform mat4 projection;
            void main() {
            //do cool stuff
            gl_Position = vec4(FIXED_POS);
            }" };

        assert_eq!(sources[0].1.trim_end(), S0);

        const S1: &str = indoc::indoc! { "# version 460 core

            struct DirectIndex {
              uint handle;
              uint generation;
            };

            layout(std430, binding = 1) buffer POD_Positions
            {
                vec4 pod_positions[];
            };

            layout(std430, binding = 2) buffer IMap_Entity
            {
                DirectIndex imap_entity[];
            };

            out vec4 outColor;

            layout(location = 0) uniform mat4 projection;
            layout(location = 1) uniform mat4 view;
            float halve(float num) {
            return num * 0.5;
            }

            void main() {
            //test
            //default
            //default
            }" };

        assert_eq!(sources[1].1.trim_end(), S1);
    }
}
