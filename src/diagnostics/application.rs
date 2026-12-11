use presentator_application::audio::AudioPortFactory;
use presentator_engine_api::{AlphaRepresentation, AudioCommand, ImageBuffer, PixelFormat};

pub(crate) fn run() -> Result<String, String> {
    probe_image_projection()?;
    probe_player_audio_port()?;
    Ok("DESKTOP_APPLICATION_PROBE OK image_projection=2 audio_adapter=PlayerAudioPortFactory media_device=not_required".into())
}

fn probe_image_projection() -> Result<(), String> {
    let padded = ImageBuffer::new(
        2,
        1,
        PixelFormat::Rgba8,
        AlphaRepresentation::Straight,
        12,
        vec![10, 20, 30, 40, 50, 60, 70, 80, 99, 99, 99, 99],
    )
    .map_err(|error| error.to_string())?
    .with_identity(17, 23);
    if padded.request_id() != Some(17) || padded.generation() != Some(23) {
        return Err("desktop image identity потеряна".into());
    }
    let projected = crate::ui::common::image::into_color_image(padded)
        .map_err(|error| format!("padded RGBA projection: {error}"))?;
    let expected = eframe::egui::ColorImage::from_rgba_unmultiplied(
        [2, 1],
        &[10, 20, 30, 40, 50, 60, 70, 80],
    );
    if projected.size != expected.size || projected.pixels != expected.pixels {
        return Err("padded RGBA projection отличается от существующей GUI-проекции".into());
    }

    let premultiplied = ImageBuffer::rgba_premultiplied(1, 1, vec![128, 64, 32, 128])
        .map_err(|error| error.to_string())?;
    let projected = crate::ui::common::image::into_color_image(premultiplied)
        .map_err(|error| format!("premultiplied projection: {error}"))?;
    let expected = eframe::egui::ColorImage::from_rgba_premultiplied(
        [1, 1],
        &[128, 64, 32, 128],
    );
    if projected.pixels != expected.pixels {
        return Err("premultiplied projection отличается от существующей GUI-проекции".into());
    }
    if ImageBuffer::rgba_straight(2, 2, vec![0; 15]).is_ok()
        || ImageBuffer::rgba_straight(u32::MAX, 2, Vec::new()).is_ok()
    {
        return Err("image buffer принял неверную длину или переполнение".into());
    }
    Ok(())
}

fn probe_player_audio_port() -> Result<(), String> {
    let factory = crate::engines::audio::player::PlayerAudioPortFactory;
    let connection = factory.create(true, false, 74);
    let mut port = connection.port;
    let path = std::env::temp_dir().join(format!(
        "presentator-desktop-audio-probe-{}.mp3",
        std::process::id()
    ));
    port.add(path.clone(), "desktop-probe.mp3".into());
    port.configure(false, true, 200);
    let info = port.info();
    if info.list || !info.repeat || info.volume != 100 || port.tracks().len() != 1 {
        return Err("PlayerAudioPort не сохранил track/configuration projection".into());
    }
    let removed = port.apply(AudioCommand::Remove { id: info.tracks[0].id });
    if removed != vec![path] || !port.tracks().is_empty() {
        return Err("PlayerAudioPort не подтвердил removal".into());
    }
    Ok(())
}
