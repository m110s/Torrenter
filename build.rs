// Icons and other resources are compiled into the binary (resources/torrenter.gresource.xml).
fn main() {
    glib_build_tools::compile_resources(
        &["resources"],
        "resources/torrenter.gresource.xml",
        "torrenter.gresource",
    );
}
