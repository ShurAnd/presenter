use std::collections::BTreeMap;

use presentator_core::interactive::{
    ExternalLinkKind, HyperlinkActionIdentity, HyperlinkTarget, HyperlinkTrigger, InteractiveRegion,
    InteractiveRegionId, SlideIdentity, TextFragmentIdentity,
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

fn direct_child<'a>(node: &'a XmlNode, name: &str) -> Option<&'a XmlNode> {
    node.children.iter().find(|child| child.name == name)
}

fn direct_children<'a>(node: &'a XmlNode, name: &'a str) -> impl Iterator<Item = &'a XmlNode> {
    node.children.iter().filter(move |child| child.name == name)
}
