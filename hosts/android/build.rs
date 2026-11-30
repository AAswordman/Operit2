/// Rejects invalid shell line endings before embedding Android terminal launchers.
fn main() {
    for path in ["src/terminal_chroot.sh", "src/system_shell_init.sh"] {
        println!("cargo:rerun-if-changed={path}");
        let script = std::fs::read(path).expect("Failed to read embedded Android terminal script");
        assert!(
            !script.contains(&b'\r'),
            "{path}: embedded Android shell scripts must use LF line endings; convert the file to LF"
        );
    }
}
