# php2rs_compatibility_tools::embedded_files

The files of PHP packages (configuration, mapping, templates) compiled
into a Rust program, with names under `vendor://`. MIT.

A PHP application finds these files in `vendor/` on the disk. A program
has no such directory, so a crate that ports a package calls `embed()`
with the path and the contents (`include_str!`). The code that looks for a
file asks `is_file()`, `is_dir()`, `read()`, `read_dir()` and
`files_below()` for the names of the scheme, as PHP asks the phar stream
wrapper.

php2rust/symfony--symfony-rs serves them through the file layer of
symfony/finder, and php2rust/doctrine--persistence-rs through its file
locators. The module does not register a stream wrapper for the functions
of `value::stream`.

The rules for the names (`.` and `..`, a directory exists when a file is
below it) are those of the phar wrapper.
