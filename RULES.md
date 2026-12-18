# Coding guidelines

## Unit tests

- If a test module exceeds 150 lines, move it into a separate `tests.rs` file. Keep only the module declaration in the original file.

  ```rust
  #[cfg(test)]
  mod tests;
  ```

- For `foo/mod.rs` and `foo.rs` alike, put the tests in `foo/tests.rs`. The test module remains a child of the original module, so `use super::*;` still gives it access to private items.
- Short test modules can stay in the original file.
- Move the tests unchanged. If a test uses a relative path in `include_str!` or `include_bytes!`, add one more `../` to the path after moving the test into a subdirectory.
- Put integration tests that exercise only the crate’s public API in the crate’s `tests/` directory.
