use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    /// The file could not be read, or refers to something that is missing.
    #[error("the 3MF file cannot be shown: {0}")]
    Package(#[from] threemf2::package::Error),
    /// The scene has nothing to draw.
    #[error("there is nothing to show")]
    Empty,
    /// The scene has a surface made from Rust code, which the GPU cannot run.
    #[error("implicit surfaces made from Rust code cannot run on the GPU, use ShaderSurface")]
    RustSurface,
    /// The box of a surface is empty or not finite.
    #[error("the bounds of an implicit surface are empty or not finite")]
    InvalidBounds,
    /// The code of a surface does not compile.
    #[error("the code of an implicit surface does not work: {0}")]
    InvalidSurface(String),
    /// Boolean shapes are nested in each other more deeply than the shader supports.
    #[error("boolean shapes are nested in more than {0} levels")]
    NestedTooDeeply(usize),
    /// The slices or toolpaths refer to something that is missing, or make no sense.
    #[error("the layers cannot be shown: {0}")]
    InvalidLayers(String),
    /// A value of the file cannot be changed this way.
    #[error("{0}")]
    InvalidEdit(String),
    /// The package cannot be written as a file.
    #[error("{0}")]
    Save(String),
    /// The project file cannot be read or written.
    #[error("the project does not work: {0}")]
    Project(String),
    /// The scene does not fit in a buffer of this GPU.
    #[error("the scene needs {needed} bytes, but this GPU only allows {available}")]
    TooLarge { needed: u64, available: u64 },
    /// The memory of the GPU is full.
    #[error("there is not enough graphics memory for {} MB. Closing other programs or tabs can help", .0.div_ceil(1 << 20))]
    OutOfMemory(u64),
    /// There is no GPU that can be used.
    #[error("no usable GPU was found: {0}")]
    NoGpu(String),
}

/// Refuses a change.
pub(crate) fn problem<T>(text: impl Into<String>) -> Result<T, Error> {
    Err(Error::InvalidEdit(text.into()))
}
