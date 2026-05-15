pub mod adat;
pub mod format;
pub mod pattern;
pub mod spdif;
pub mod validate;
pub mod wav;
pub mod wave;

pub type CoreResult<T> = Result<T, String>;
