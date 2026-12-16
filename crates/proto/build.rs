fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../../protocol/lnex.proto");
    println!("cargo:rerun-if-changed=../../protocol/lnex/v5");
    prost_build::compile_protos(&["../../protocol/lnex.proto"], &["../../protocol/"])?;
    prost_build::compile_protos(
        &[
            "../../protocol/lnex/v5/envelope.proto",
            "../../protocol/lnex/v5/error.proto",
            "../../protocol/lnex/v5/handshake.proto",
        ],
        &["../../protocol/"],
    )?;
    Ok(())
}
