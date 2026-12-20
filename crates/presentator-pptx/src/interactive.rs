use std::collections::BTreeMap;

use presentator_core::interactive::{
    EmbeddedMedia, EmbeddedMediaKind, EmbeddedMediaStartMode, ExternalLinkKind,
    HyperlinkActionIdentity, HyperlinkTarget, HyperlinkTrigger, InteractiveRegion,
    InteractiveRegionId, InteractiveTrigger, MediaIdentity, SlideIdentity, TextFragmentIdentity,
    TriggerEffect, TriggerIdentity, TriggerVisibility,
};

use super::{
    has_extension, has_uri_scheme, is_presentation_target, normalize_part_target, Relationship,
    XmlNode,
};

pub(crate) fn collect_slide_regions(
    slide: &XmlNode,
    slide_part: &str,
    identity: SlideIdentity,
    relationships: &BTreeMap<String, Relationship>,
    slides: &BTreeMap<String, SlideIdentity>,
) -> Result<Vec<InteractiveRegion>, String> {
    let mut regions = Vec::new();
    let mut occurrences = BTreeMap::new();
    let mut next_shape = 0u32;
    collect_node_regions(
        slide,
        slide_part,
        identity,
        relationships,
        slides,
        None,
        &mut occurrences,
        &mut next_shape,
        &mut regions,
    )?;
    Ok(regions)
}

#[allow(clippy::too_many_arguments)]
fn collect_node_regions(
    node: &XmlNode,
    slide_part: &str,
    identity: SlideIdentity,
    relationships: &BTreeMap<String, Relationship>,
    slides: &BTreeMap<String, SlideIdentity>,
    inherited_shape: Option<(u32, u32)>,
    occurrences: &mut BTreeMap<u32, u32>,
    next_shape: &mut u32,
    regions: &mut Vec<InteractiveRegion>,
) -> Result<(), String> {
    let own_properties = direct_child(node, "cNvPr").or_else(|| {
        node.children
            .iter()
            .filter(|child| child.name.starts_with("nv"))
            .find_map(|child| direct_child(child, "cNvPr"))
    });
    let own_shape = own_properties
        .and_then(|properties| properties.attribute("id"))
        .and_then(|id| id.parse::<u32>().ok())
        .filter(|id| *id > 0);
    let shape = own_shape
        .map(|id| {
            let index = *next_shape;
            *next_shape = next_shape.saturating_add(1);
            (id, index)
        })
        .or(inherited_shape);
    if let (Some(properties), Some((shape_id, source_shape_index))) = (own_properties, shape) {
        for (name, trigger) in [("hlinkClick", HyperlinkTrigger::Click), ("hlinkHover", HyperlinkTrigger::Hover)] {
            for link in direct_children(properties, name) {
                push_region(
                    link,
                    trigger,
                    None,
                    shape_id,
                    source_shape_index,
                    slide_part,
                    identity,
                    relationships,
                    slides,
                    occurrences,
                    regions,
                )?;
            }
        }
    }
    let mut paragraph_index = 0u32;
    for child in &node.children {
        if own_properties.is_some()
            && child.name.starts_with("nv")
            && direct_child(child, "cNvPr").is_some()
        {
            continue;
        }
        if shape.is_some() && child.name == "p" {
            let (shape_id, source_shape_index) = shape.expect("checked");
            collect_paragraph_regions(
                child,
                paragraph_index,
                shape_id,
                source_shape_index,
                slide_part,
                identity,
                relationships,
                slides,
                occurrences,
                regions,
            )?;
            paragraph_index = paragraph_index.saturating_add(1);
        }
        collect_node_regions(
            child,
            slide_part,
            identity,
            relationships,
            slides,
            shape,
            occurrences,
            next_shape,
            regions,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn collect_paragraph_regions(
    paragraph: &XmlNode,
    paragraph_index: u32,
    shape_id: u32,
    source_shape_index: u32,
    slide_part: &str,
    identity: SlideIdentity,
    relationships: &BTreeMap<String, Relationship>,
    slides: &BTreeMap<String, SlideIdentity>,
    occurrences: &mut BTreeMap<u32, u32>,
    regions: &mut Vec<InteractiveRegion>,
) -> Result<(), String> {
    let runs = paragraph
        .children
        .iter()
        .filter(|child| matches!(child.name.as_str(), "r" | "fld"));
    for (run_index, run) in runs.enumerate() {
        let Some(properties) = direct_child(run, "rPr") else { continue };
        for (name, trigger) in [("hlinkClick", HyperlinkTrigger::Click), ("hlinkHover", HyperlinkTrigger::Hover)] {
            for link in direct_children(properties, name) {
                push_region(
                    link,
                    trigger,
                    Some(TextFragmentIdentity {
                        paragraph_index,
                        run_index: run_index as u32,
                    }),
                    shape_id,
                    source_shape_index,
                    slide_part,
                    identity,
                    relationships,
                    slides,
                    occurrences,
                    regions,
                )?;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn push_region(
    link: &XmlNode,
    trigger: HyperlinkTrigger,
    text: Option<TextFragmentIdentity>,
    shape_id: u32,
    source_shape_index: u32,
    slide_part: &str,
    slide: SlideIdentity,
    relationships: &BTreeMap<String, Relationship>,
    slides: &BTreeMap<String, SlideIdentity>,
    occurrences: &mut BTreeMap<u32, u32>,
    regions: &mut Vec<InteractiveRegion>,
) -> Result<(), String> {
    let relationship_id = link
        .attributes
        .iter()
        .find(|attribute| {
            attribute.name == "id"
                && attribute
                    .namespace
                    .as_deref()
                    .is_some_and(super::is_relationship_namespace)
        })
        .map(|attribute| attribute.value.clone())
        .filter(|id| !id.is_empty());
    let action = link
        .attribute("action")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let relationship = relationship_id.as_ref().and_then(|id| relationships.get(id));
    let target = resolve_target(action.as_str(), relationship, slide_part, slides)?;
    let occurrence = occurrences.entry(shape_id).or_insert(0);
    let action_identity = HyperlinkActionIdentity {
        relationship_id,
        action,
        trigger,
        text,
        occurrence: *occurrence,
    };
    *occurrence = occurrence.saturating_add(1);
    regions.push(InteractiveRegion {
        id: InteractiveRegionId {
            presentation_sha256: String::new(),
            slide_id: slide.id,
            slide_number: slide.number,
            shape_id,
            action: action_identity,
        },
        target,
        source_shape_index,
    });
    Ok(())
}

fn resolve_target(
    action: &str,
    relationship: Option<&Relationship>,
    slide_part: &str,
    slides: &BTreeMap<String, SlideIdentity>,
) -> Result<HyperlinkTarget, String> {
    if action.starts_with("ppaction://hlinksldjump")
        || (action.is_empty() && relationship.is_some_and(|link| link.kind.ends_with("/slide")))
    {
        let Some(relationship) = relationship.filter(|link| !link.external) else {
            return Ok(HyperlinkTarget::Unsupported);
        };
        let target = normalize_part_target(slide_part, &relationship.target)?;
        return Ok(slides.get(&target).map_or(HyperlinkTarget::Unsupported, |slide| {
            HyperlinkTarget::Slide {
                slide_id: slide.id,
                slide_number: slide.number,
            }
        }));
    }
    if action.starts_with("ppaction://hlinkshowjump") {
        let jump = action
            .split_once('?')
            .and_then(|(_, query)| {
                query.split('&').find_map(|part| part.strip_prefix("jump="))
            })
            .unwrap_or_default();
        return Ok(match jump {
            "firstslide" => HyperlinkTarget::FirstSlide,
            "lastslide" => HyperlinkTarget::LastSlide,
            "nextslide" => HyperlinkTarget::NextSlide,
            "previousslide" => HyperlinkTarget::PreviousSlide,
            "lastslideviewed" => HyperlinkTarget::LastViewedSlide,
            _ => HyperlinkTarget::Unsupported,
        });
    }
    if matches!(action, "ppaction://hlinkfile" | "ppaction://hlinkpres")
        || (action.is_empty() && relationship.is_some_and(|link| link.external))
    {
        let Some(target) = relationship.map(|link| link.target.as_str()) else {
            return Ok(HyperlinkTarget::Unsupported);
        };
        let classification = if super::is_online_target(target) {
            ExternalLinkKind::Http
        } else if is_network_target(target) {
            ExternalLinkKind::NetworkPath
        } else if is_local_file_uri(target) {
            ExternalLinkKind::LocalFile
        } else if is_presentation_target(target) {
            ExternalLinkKind::ExternalPresentation
        } else if has_uri_scheme(target) {
            ExternalLinkKind::Unsupported
        } else if has_extension(target, &presentator_core::material::POWERPOINT_EXTS) {
            ExternalLinkKind::ExternalPresentation
        } else {
            ExternalLinkKind::LocalFile
        };
        return Ok(HyperlinkTarget::External {
            target: target.to_string(),
            classification,
        });
    }
    Ok(HyperlinkTarget::Unsupported)
}

fn is_local_file_uri(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    lower.starts_with("file:///") || lower.starts_with("file://localhost/")
}

fn is_network_target(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    target.starts_with("\\\\")
        || target.starts_with("//")
        || lower.starts_with("file:///\\\\")
        || lower.starts_with("file:////")
        || lower
            .strip_prefix("file://")
            .is_some_and(|rest| !rest.starts_with('/') && !rest.starts_with("localhost/"))
}

pub(crate) fn collect_slide_triggers(
    slide: &XmlNode,
    identity: SlideIdentity,
) -> Vec<InteractiveTrigger> {
    let mut shape_indices = BTreeMap::new();
    let mut next_shape = 0u32;
    collect_shape_indices(slide, &mut next_shape, &mut shape_indices);
    let mut nodes = Vec::new();
    slide.descendants(&mut nodes);
    let mut output = Vec::new();
    for sequence in nodes.into_iter().filter(|node| node.name == "seq") {
        let Some(properties) = direct_child(sequence, "cTn").filter(|node| {
            node.attribute("nodeType") == Some("interactiveSeq")
        }) else {
            continue;
        };
        let Some(sequence_id) = properties
            .attribute("id")
            .and_then(|id| id.parse::<u32>().ok())
            .filter(|id| *id > 0)
        else {
            continue;
        };
        let Some(shape_id) = direct_child(properties, "stCondLst")
            .and_then(|conditions| direct_children(conditions, "cond").find(|condition| {
                condition.attribute("evt") == Some("onClick")
            }))
            .and_then(|condition| direct_child(condition, "tgtEl"))
            .and_then(|target| direct_child(target, "spTgt"))
            .and_then(|target| target.attribute("spid"))
            .and_then(|id| id.parse::<u32>().ok())
            .filter(|id| *id > 0)
        else {
            continue;
        };
        let restartable = direct_child(properties, "endSync")
            .and_then(|end| direct_child(end, "rtn"))
            .is_some_and(|node| node.attribute("val") == Some("all"));
        let Some(groups) = direct_child(properties, "childTnLst") else {
            continue;
        };
        for (group_index, group) in direct_children(groups, "par").enumerate() {
            let mut effect_nodes = Vec::new();
            group.descendants(&mut effect_nodes);
            let mut effects = Vec::new();
            for effect in effect_nodes.into_iter().filter(|node| {
                node.name == "cTn"
                    && matches!(
                        node.attribute("nodeType"),
                        Some("clickEffect" | "withEffect" | "afterEffect")
                    )
            }) {
                let Some(effect_id) = effect
                    .attribute("id")
                    .and_then(|id| id.parse::<u32>().ok())
                    .filter(|id| *id > 0)
                else {
                    continue;
                };
                let preset_class = effect.attribute("presetClass").unwrap_or_default().to_string();
                let preset_id = effect.attribute("presetID").and_then(|id| id.parse::<u32>().ok());
                let mut targets = Vec::new();
                let mut descendants = Vec::new();
                effect.descendants(&mut descendants);
                for target in descendants.iter().filter(|node| node.name == "spTgt") {
                    if let Some(target_shape_id) = target
                        .attribute("spid")
                        .and_then(|id| id.parse::<u32>().ok())
                        .filter(|id| *id > 0)
                    {
                        if !targets.contains(&target_shape_id) {
                            targets.push(target_shape_id);
                        }
                    }
                }
                for target_shape_id in targets {
                    effects.push(TriggerEffect {
                        effect_id,
                        target_shape_id,
                        preset_class: preset_class.clone(),
                        preset_id,
                        visibility: effect_visibility(effect, &preset_class),
                    });
                }
            }
            if effects.is_empty() {
                continue;
            }
            output.push(InteractiveTrigger {
                id: TriggerIdentity {
                    presentation_sha256: String::new(),
                    slide_id: identity.id,
                    slide_number: identity.number,
                    shape_id,
                    sequence_id,
                    group_index: group_index as u32,
                },
                source_shape_index: shape_indices.get(&shape_id).copied().unwrap_or(u32::MAX),
                restartable,
                source_initially_hidden: main_sequence_reveals(slide, shape_id),
                effects,
            });
        }
    }
    output
}

fn collect_shape_indices(
    node: &XmlNode,
    next_shape: &mut u32,
    output: &mut BTreeMap<u32, u32>,
) {
    let properties = direct_child(node, "cNvPr").or_else(|| {
        node.children
            .iter()
            .filter(|child| child.name.starts_with("nv"))
            .find_map(|child| direct_child(child, "cNvPr"))
    });
    if let Some(shape_id) = properties
        .and_then(|properties| properties.attribute("id"))
        .and_then(|id| id.parse::<u32>().ok())
        .filter(|id| *id > 0)
    {
        output.entry(shape_id).or_insert(*next_shape);
        *next_shape = next_shape.saturating_add(1);
    }
    for child in &node.children {
        collect_shape_indices(child, next_shape, output);
    }
}

fn main_sequence_reveals(slide: &XmlNode, shape_id: u32) -> bool {
    let mut nodes = Vec::new();
    slide.descendants(&mut nodes);
    nodes.into_iter().any(|effect| {
        if effect.name != "cTn" || effect.attribute("presetClass") != Some("entr") {
            return false;
        }
        let inside_main = effect.attribute("nodeType").is_some();
        if !inside_main {
            return false;
        }
        let mut descendants = Vec::new();
        effect.descendants(&mut descendants);
        descendants.iter().any(|target| {
            target.name == "spTgt" && target.attribute("spid") == Some(&shape_id.to_string())
        })
            && nodes_contain_main_sequence(slide, effect)
    })
}

fn nodes_contain_main_sequence(slide: &XmlNode, effect: &XmlNode) -> bool {
    fn contains(node: &XmlNode, needle: &XmlNode, inside: bool) -> bool {
        let inside = inside || node.attribute("nodeType") == Some("mainSeq");
        if std::ptr::eq(node, needle) {
            return inside;
        }
        node.children.iter().any(|child| contains(child, needle, inside))
    }
    contains(slide, effect, false)
}

fn effect_visibility(effect: &XmlNode, preset_class: &str) -> TriggerVisibility {
    match preset_class {
        "entr" => return TriggerVisibility::Reveal,
        "exit" => return TriggerVisibility::Hide,
        _ => {}
    }
    let mut nodes = Vec::new();
    effect.descendants(&mut nodes);
    for node in nodes {
        if node.name == "strVal" && node.attribute("val") == Some("visible") {
            return TriggerVisibility::Reveal;
        }
        if node.name == "strVal" && node.attribute("val") == Some("hidden") {
            return TriggerVisibility::Hide;
        }
    }
    TriggerVisibility::Unknown
}

pub(crate) fn collect_slide_media(
    slide: &XmlNode,
    slide_part: &str,
    identity: SlideIdentity,
    relationships: &BTreeMap<String, Relationship>,
) -> Result<Vec<EmbeddedMedia>, String> {
    let mut shape_indices = BTreeMap::new();
    let mut next_shape = 0u32;
    collect_shape_indices(slide, &mut next_shape, &mut shape_indices);
    let timing = media_timing(slide);
    let volumes = media_volumes(slide);
    let mut output = Vec::new();
    collect_media_containers(
        slide,
        slide_part,
        identity,
        relationships,
        &shape_indices,
        &timing,
        &volumes,
        &mut output,
    )?;
    Ok(output)
}

fn media_timing(slide: &XmlNode) -> BTreeMap<u32, (EmbeddedMediaStartMode, Option<u32>)> {
    let mut nodes = Vec::new();
    slide.descendants(&mut nodes);
    let mut output = BTreeMap::new();
    for node in nodes {
        if matches!(node.name.as_str(), "video" | "audio") {
            let Some(media_node) = direct_child(node, "cMediaNode") else { continue };
            let Some(properties) = direct_child(media_node, "cTn") else { continue };
            let mode = start_mode(properties);
            let action_id = action_id(properties);
            for shape_id in media_targets(node) {
                output.insert(shape_id, (mode, action_id));
            }
            continue;
        }
        if node.name != "cTn" {
            continue;
        }
        let Some(children) = direct_child(node, "childTnLst") else { continue };
        for command in direct_children(children, "cmd") {
            if command.attribute("cmd").is_none_or(|command| {
                !command.to_ascii_lowercase().contains("play")
                    && !command.to_ascii_lowercase().contains("stop")
            }) {
                continue;
            }
            let mode = start_mode(node);
            let action_id = action_id(node);
            for shape_id in media_targets(command) {
                output.entry(shape_id).or_insert((mode, action_id));
            }
        }
    }
    output
}

fn media_volumes(slide: &XmlNode) -> BTreeMap<u32, u32> {
    let mut nodes = Vec::new();
    slide.descendants(&mut nodes);
    let mut output = BTreeMap::new();
    for node in nodes.into_iter().filter(|node| matches!(node.name.as_str(), "video" | "audio")) {
        let Some(media_node) = direct_child(node, "cMediaNode") else { continue };
        let Some(volume) = media_node
            .attribute("vol")
            .and_then(|volume| volume.parse::<u32>().ok())
        else {
            continue;
        };
        for shape_id in media_targets(node) {
            output.insert(shape_id, volume);
        }
    }
    output
}

fn start_mode(properties: &XmlNode) -> EmbeddedMediaStartMode {
    let delay = direct_child(properties, "stCondLst")
        .and_then(|conditions| direct_children(conditions, "cond").next())
        .and_then(|condition| condition.attribute("delay"));
    match delay {
        Some("indefinite") => EmbeddedMediaStartMode::Click,
        Some(delay) if delay.parse::<u64>().is_ok() => EmbeddedMediaStartMode::Auto,
        _ => EmbeddedMediaStartMode::Unknown,
    }
}

fn action_id(properties: &XmlNode) -> Option<u32> {
    properties
        .attribute("id")
        .and_then(|id| id.parse::<u32>().ok())
        .filter(|id| *id > 0)
}

fn media_targets(node: &XmlNode) -> Vec<u32> {
    let mut descendants = Vec::new();
    node.descendants(&mut descendants);
    let mut targets = Vec::new();
    for target in descendants.into_iter().filter(|node| node.name == "spTgt") {
        if let Some(shape_id) = target
            .attribute("spid")
            .and_then(|id| id.parse::<u32>().ok())
            .filter(|id| *id > 0)
        {
            if !targets.contains(&shape_id) {
                targets.push(shape_id);
            }
        }
    }
    targets
}

#[allow(clippy::too_many_arguments)]
fn collect_media_containers(
    node: &XmlNode,
    slide_part: &str,
    identity: SlideIdentity,
    relationships: &BTreeMap<String, Relationship>,
    shape_indices: &BTreeMap<u32, u32>,
    timing: &BTreeMap<u32, (EmbeddedMediaStartMode, Option<u32>)>,
    volumes: &BTreeMap<u32, u32>,
    output: &mut Vec<EmbeddedMedia>,
) -> Result<(), String> {
    if super::is_media_container(&node.name) {
        let properties = direct_child(node, "cNvPr").or_else(|| {
            node.children
                .iter()
                .filter(|child| child.name.starts_with("nv"))
                .find_map(|child| direct_child(child, "cNvPr"))
        });
        let Some(shape_id) = properties
            .and_then(|properties| properties.attribute("id"))
            .and_then(|id| id.parse::<u32>().ok())
            .filter(|id| *id > 0)
        else {
            return Ok(());
        };
        let mut descendants = Vec::new();
        node.descendants(&mut descendants);
        let mut candidates = Vec::new();
        let mut embedded_relationship = None;
        for child in &descendants {
            let primary = matches!(child.name.as_str(), "videoFile" | "audioFile");
            for attribute in &child.attributes {
                if !matches!(attribute.name.as_str(), "id" | "embed" | "link")
                    || attribute.value.is_empty()
                    || !attribute.namespace.as_deref().is_some_and(super::is_relationship_namespace)
                {
                    continue;
                }
                let Some(relationship) = relationships.get(&attribute.value) else { continue };
                if !super::is_media_relationship(&relationship.kind) {
                    continue;
                }
                if child.name == "media" && attribute.name == "embed" {
                    embedded_relationship = Some(relationship.id.clone());
                }
                candidates.push((relationship, primary));
            }
        }
        candidates.sort_by_key(|(relationship, primary)| (!*primary, relationship.id.clone()));
        let mut selected = None;
        for (relationship, _) in candidates {
            if relationship.external {
                continue;
            }
            let kind = match super::media_kind(relationship) {
                super::MediaKind::Video => EmbeddedMediaKind::Video,
                super::MediaKind::Audio => EmbeddedMediaKind::Audio,
                super::MediaKind::Other => continue,
            };
            let target = super::normalize_part_target(slide_part, &relationship.target)?;
            selected = Some((relationship, kind, target));
            break;
        }
        let Some((relationship, kind, target)) = selected else { return Ok(()) };
        let media_action = properties
            .and_then(|properties| direct_children(properties, "hlinkClick").next())
            .and_then(|link| link.attribute("action"))
            .is_some_and(|action| action.eq_ignore_ascii_case("ppaction://media"));
        let (start_mode, action_id) = timing.get(&shape_id).copied().unwrap_or((
            if media_action {
                EmbeddedMediaStartMode::Click
            } else {
                EmbeddedMediaStartMode::Unknown
            },
            None,
        ));
        let volume = volumes.get(&shape_id).copied();
        output.push(EmbeddedMedia {
            id: MediaIdentity {
                presentation_sha256: String::new(),
                slide_id: identity.id,
                slide_number: identity.number,
                shape_id,
                relationship_id: relationship.id.clone(),
                action_id,
            },
            kind,
            start_mode,
            source_shape_index: shape_indices.get(&shape_id).copied().unwrap_or(u32::MAX),
            target,
            media_relationship_id: embedded_relationship
                .filter(|id| id != &relationship.id),
            volume,
        });
        return Ok(());
    }
    for child in &node.children {
        collect_media_containers(
            child,
            slide_part,
            identity,
            relationships,
            shape_indices,
            timing,
            volumes,
            output,
        )?;
    }
    Ok(())
}

fn direct_child<'a>(node: &'a XmlNode, name: &str) -> Option<&'a XmlNode> {
    node.children.iter().find(|child| child.name == name)
}

fn direct_children<'a>(node: &'a XmlNode, name: &'a str) -> impl Iterator<Item = &'a XmlNode> {
    node.children.iter().filter(move |child| child.name == name)
}

#[cfg(test)]
mod trigger_tests {
    use super::*;

    #[test]
    fn trigger_groups_have_stable_sequence_effect_and_visibility_identity() {
        let xml = br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id="7" name="button"/></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="9" name="target"/></p:nvSpPr></p:sp></p:spTree></p:cSld><p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst><p:seq><p:cTn id="20" restart="whenNotActive" nodeType="interactiveSeq"><p:stCondLst><p:cond evt="onClick"><p:tgtEl><p:spTgt spid="7"/></p:tgtEl></p:cond></p:stCondLst><p:endSync><p:rtn val="all"/></p:endSync><p:childTnLst><p:par><p:cTn id="21"><p:childTnLst><p:par><p:cTn id="22" presetID="1" presetClass="entr" nodeType="clickEffect"><p:childTnLst><p:set><p:cBhvr><p:tgtEl><p:spTgt spid="9"/></p:tgtEl></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set></p:childTnLst></p:cTn></p:par><p:par><p:cTn id="23" presetID="10" presetClass="entr" nodeType="withEffect"><p:childTnLst><p:animEffect transition="in" filter="fade"><p:cBhvr><p:tgtEl><p:spTgt spid="9"/></p:tgtEl></p:cBhvr></p:animEffect></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par><p:par><p:cTn id="24"><p:childTnLst><p:par><p:cTn id="25" presetID="1" presetClass="exit" nodeType="clickEffect"><p:childTnLst><p:set><p:cBhvr><p:tgtEl><p:spTgt spid="9"/></p:tgtEl></p:cBhvr><p:to><p:strVal val="hidden"/></p:to></p:set></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing></p:sld>"#;
        let slide = super::super::parse_xml(xml).unwrap();
        let triggers = collect_slide_triggers(
            &slide,
            SlideIdentity { id: 256, number: 1, hidden: false },
        );
        assert_eq!(triggers.len(), 2);
        assert_eq!(triggers[0].id.shape_id, 7);
        assert_eq!(triggers[0].id.sequence_id, 20);
        assert_eq!(triggers[0].id.group_index, 0);
        assert_eq!(triggers[1].id.group_index, 1);
        assert_eq!(triggers[0].effects.len(), 2);
        assert_eq!(triggers[0].effects[0].target_shape_id, 9);
        assert_eq!(triggers[0].effects[0].visibility, TriggerVisibility::Reveal);
        assert_eq!(triggers[1].effects[0].visibility, TriggerVisibility::Hide);
        assert!(triggers[0].restartable);
        assert!(triggers[0].id.is_valid() == false);
        triggers.into_iter().for_each(|mut trigger| {
            trigger.id.bind_material(&"a".repeat(64));
            assert!(trigger.id.is_valid());
        });
    }

    #[test]
    fn compact_powerpoint_trigger_corpus_has_expected_groups() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/ooxml/fixtures");
        let basic = super::super::analyze_pptx(&root.join("triggers-basic.pptx")).unwrap();
        assert_eq!(basic.interactive_triggers.len(), 2);
        assert_ne!(basic.interactive_triggers[0].id.shape_id, basic.interactive_triggers[1].id.shape_id);
        assert!(basic.interactive_triggers.iter().all(|trigger| {
            trigger.id.group_index == 0
                && trigger.effects.iter().any(|effect| effect.visibility == TriggerVisibility::Reveal)
        }));
        let repeat = super::super::analyze_pptx(&root.join("triggers-repeat.pptx")).unwrap();
        assert_eq!(repeat.interactive_triggers.len(), 2);
        assert_eq!(repeat.interactive_triggers[0].effects.len(), 2);
        assert_eq!(repeat.interactive_triggers[1].effects[0].visibility, TriggerVisibility::Hide);
        assert_eq!(repeat.interactive_triggers[0].id.sequence_id, repeat.interactive_triggers[1].id.sequence_id);
        assert_ne!(repeat.interactive_triggers[0].id, repeat.interactive_triggers[1].id);
        let navigation = super::super::analyze_pptx(&root.join("triggers-navigation.pptx")).unwrap();
        assert_eq!(navigation.interactive_triggers.len(), 1);
        assert_eq!(navigation.slide_count, 3);
        let visibility = super::super::analyze_pptx(&root.join("triggers-visibility.pptx")).unwrap();
        assert_eq!(visibility.interactive_triggers.len(), 2);
    }
}


#[cfg(test)]
mod media_tests {
    use super::*;

    fn relationships() -> BTreeMap<String, Relationship> {
        [
            ("rId2", "http://schemas.microsoft.com/office/2007/relationships/media"),
            ("rId3", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video"),
        ]
        .into_iter()
        .map(|(id, kind)| {
            (
                id.to_string(),
                Relationship {
                    id: id.to_string(),
                    kind: kind.to_string(),
                    target: "../media/media1.mp4".into(),
                    external: false,
                },
            )
        })
        .collect()
    }

    fn slide(delay: &str) -> XmlNode {
        super::super::parse_xml(format!(
            "<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><p:cSld><p:spTree><p:pic><p:nvPicPr><p:cNvPr id=\"6\" name=\"MEDIA\"><a:hlinkClick r:id=\"\" action=\"ppaction://media\"/></p:cNvPr><p:nvPr><a:videoFile r:link=\"rId3\"/><p:extLst><p:ext><p14:media xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" r:embed=\"rId2\"/></p:ext></p:extLst></p:nvPr></p:nvPicPr></p:pic></p:spTree></p:cSld><p:timing><p:tnLst><p:par><p:cTn id=\"1\"><p:childTnLst><p:video><p:cMediaNode vol=\"80000\"><p:cTn id=\"2\"><p:stCondLst><p:cond delay=\"{delay}\"/></p:stCondLst></p:cTn><p:tgtEl><p:spTgt spid=\"6\"/></p:tgtEl></p:cMediaNode></p:video></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing></p:sld>"
        ).as_bytes()).unwrap()
    }

    #[test]
    fn media_identity_includes_slide_shape_relationship_and_timing() {
        let auto = collect_slide_media(
            &slide("0"),
            "ppt/slides/slide1.xml",
            SlideIdentity { id: 256, number: 1, hidden: false },
            &relationships(),
        ).unwrap();
        assert_eq!(auto.len(), 1);
        assert_eq!(auto[0].kind, EmbeddedMediaKind::Video);
        assert_eq!(auto[0].start_mode, EmbeddedMediaStartMode::Auto);
        assert_eq!(auto[0].id.slide_id, 256);
        assert_eq!(auto[0].id.shape_id, 6);
        assert_eq!(auto[0].id.relationship_id, "rId3");
        assert_eq!(auto[0].id.action_id, Some(2));
        assert_eq!(auto[0].media_relationship_id.as_deref(), Some("rId2"));
        assert_eq!(auto[0].target, "ppt/media/media1.mp4");
        assert_eq!(auto[0].volume, Some(80000));

        let click = collect_slide_media(
            &slide("indefinite"),
            "ppt/slides/slide2.xml",
            SlideIdentity { id: 257, number: 2, hidden: false },
            &relationships(),
        ).unwrap();
        assert_eq!(click[0].start_mode, EmbeddedMediaStartMode::Click);
        assert_ne!(auto[0].id, click[0].id);
        assert!(!click[0].id.is_valid());
    }

    #[test]
    fn embedded_media_fixture_preserves_auto_and_click_modes() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/interactive");
        let analysis = super::super::analyze_pptx(
            &root.join("Presentator_143_Embedded_Media_Test.pptx"),
        ).unwrap();
        let modes = analysis
            .embedded_media
            .iter()
            .map(|media| (media.id.slide_id, media.start_mode))
            .collect::<Vec<_>>();
        assert_eq!(modes, [
            (256, EmbeddedMediaStartMode::Auto),
            (257, EmbeddedMediaStartMode::Click),
            (258, EmbeddedMediaStartMode::Auto),
            (259, EmbeddedMediaStartMode::Click),
        ]);
    }

    #[test]
    fn external_media_is_not_an_embedded_executor_target() {
        let mut relationships = relationships();
        for relationship in relationships.values_mut() {
            relationship.external = true;
            relationship.target = "https://example.invalid/media1.mp4".into();
        }
        let media = collect_slide_media(
            &slide("0"),
            "ppt/slides/slide1.xml",
            SlideIdentity { id: 256, number: 1, hidden: false },
            &relationships,
        ).unwrap();
        assert!(media.is_empty());
    }
}
