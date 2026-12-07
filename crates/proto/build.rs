fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../../protocol/lnex.proto");
    prost_build::compile_protos(&["../../protocol/lnex.proto"], &["../../protocol/"])?;
    Ok(())
}
