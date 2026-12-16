fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../../protocol/lnex.proto");
    println!("cargo:rerun-if-changed=../../protocol/lnex/v5");
    prost_build::compile_protos(&["../../protocol/lnex.proto"], &["../../protocol/"])?;
    prost_build::compile_protos(
        &[
            "../../protocol/lnex/v5/core/envelope.proto",
            "../../protocol/lnex/v5/core/error.proto",
            "../../protocol/lnex/v5/core/handshake.proto",
            "../../protocol/lnex/v5/devices/devices.proto",
            "../../protocol/lnex/v5/devices/blobs.proto",
            "../../protocol/lnex/v5/devices/enrollment.proto",
            "../../protocol/lnex/v5/devices/voice.proto",
            "../../protocol/lnex/v5/chat/chat.proto",
            "../../protocol/lnex/v5/channels/channels.proto",
            "../../protocol/lnex/v5/social/dm.proto",
            "../../protocol/lnex/v5/social/e2ee_dm.proto",
            "../../protocol/lnex/v5/social/friends.proto",
            "../../protocol/lnex/v5/social/presence.proto",
        ],
        &["../../protocol/"],
    )?;
    Ok(())
}
