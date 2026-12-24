pub mod apppath;
pub mod apps;
pub mod fixture;
pub mod jsvalue;
pub mod lines;
pub mod shares;

pub use apppath::same_app_path;

pub fn crate_ready() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_is_ready() {
        assert!(crate_ready());
    }
}
