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
            "../../protocol/lnex/v5/guilds/guilds.proto",
            "../../protocol/lnex/v5/guilds/roles.proto",
            "../../protocol/lnex/v5/guilds/invites.proto",
            "../../protocol/lnex/v5/guilds/audit.proto",
            "../../protocol/lnex/v5/content/webhooks.proto",
            "../../protocol/lnex/v5/content/media.proto",
            "../../protocol/lnex/v5/content/attachments.proto",
            "../../protocol/lnex/v5/content/settings.proto",
            "../../protocol/lnex/v5/forums/forums.proto",
            "../../protocol/lnex/v5/control/disconnect.proto",
        ],
        &["../../protocol/"],
    )?;
    Ok(())
}
