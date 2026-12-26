fn main() {
    ssx_core::self_check::answer();
    ssx_core::program_build!();
    ssx_movie::isolate::serve();
}
