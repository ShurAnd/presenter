use quick_xml::events::Event;
use quick_xml::name::{LocalName, QName, ResolveResult};
use quick_xml::{NsReader, XmlVersion};
use presentator_core::interactive::{EmbeddedMedia, InteractiveRegion, InteractiveTrigger, SlideIdentity};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

mod interactive;

pub const MAX_XML_BYTES: u64 = 4 * 1024 * 1024;
const MAX_TOTAL_XML_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 16_384;
const MAX_XML_DEPTH: usize = 256;
const MAX_XML_NODES: usize = 200_000;
const RELATIONSHIPS_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const STRICT_RELATIONSHIPS_NS: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";

#[allow(dead_code)] // полная модель достоверности используется по мере подключения runtime
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AnimationConfidence {
    #[default]
    Unknown,
    NoSequentialAnimations,
    Estimated,
    Preloaded,
    RuntimeConfirmed,
    Conflict,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SlideAnimationInfo {
    pub slide: u32,
    pub effect_count: usize,
    /// Предполагаемое число последовательных нажатий Next. `None` — неизвестно.
    pub estimated_steps: Option<u32>,
    pub has_on_click: bool,
    pub has_automatic: bool,
    pub has_triggers: bool,
    pub confidence: AnimationConfidence,
}

impl SlideAnimationInfo {
    /// Значение для безопасной навигации: неизвестная сложная структура с
    /// эффектами консервативно считается хотя бы одним шагом.
    pub fn navigation_steps(&self) -> Option<u32> {
        self.estimated_steps.or_else(|| {
            (self.effect_count > 0 && self.confidence == AnimationConfidence::Unknown)
                .then_some(1)
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PptxAnalysis {
    pub slide_count: usize,
    pub animation_slides: BTreeSet<u32>,
    pub stepped_animation_slides: BTreeSet<u32>,
    pub automatic_animation_slides: BTreeSet<u32>,
    pub trigger_animation_slides: BTreeSet<u32>,
    pub transition_slides: BTreeSet<u32>,
    pub automatic_transition_slides: BTreeSet<u32>,
    pub media_objects: Vec<MediaObject>,
    pub external_dependencies: Vec<ExternalDependency>,
    pub web_links: Vec<SlideTarget>,
    pub slide_animations: BTreeMap<u32, SlideAnimationInfo>,
    pub slides: Vec<SlideIdentity>,
    pub interactive_regions: Vec<InteractiveRegion>,
    pub interactive_triggers: Vec<InteractiveTrigger>,
    pub embedded_media: Vec<EmbeddedMedia>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MediaKind {
    Video,
    Audio,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaObject {
    pub slide: u32,
    pub kind: MediaKind,
    pub target: String,
    pub embedded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExternalKind {
    LinkedVideo,
    LinkedAudio,
    LinkedMedia,
    PresentationLink,
    VideoLink,
    AudioLink,
    OtherFile,
    Internet,
}

impl ExternalKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::LinkedVideo => "связанное видео",
            Self::LinkedAudio => "связанное аудио",
            Self::LinkedMedia => "связанный медиаобъект",
            Self::PresentationLink => "ссылка на презентацию",
            Self::VideoLink => "ссылка на видеофайл",
            Self::AudioLink => "ссылка на аудиофайл",
            Self::OtherFile => "внешний файл",
            Self::Internet => "интернет-зависимость",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExternalStatus {
    LocalExists,
    Missing,
    Unresolvable,
    Online,
}

impl ExternalStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalExists => "существует на Controller",
            Self::Missing => "отсутствует",
            Self::Unresolvable => "путь не удалось безопасно разрешить",
            Self::Online => "сетевой ресурс не загружался",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalDependency {
    pub slide: Option<u32>,
    pub kind: ExternalKind,
    pub target: String,
    pub status: ExternalStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideTarget {
    pub slide: Option<u32>,
    pub target: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaSummary {
    pub objects: usize,
    pub unique_files: usize,
    pub slides: usize,
}

impl PptxAnalysis {
    pub fn embedded_media(&self, kind: MediaKind) -> MediaSummary {
        let objects: Vec<_> = self
            .media_objects
            .iter()
            .filter(|object| object.embedded && object.kind == kind)
            .collect();
        MediaSummary {
            objects: objects.len(),
            unique_files: objects.iter().map(|object| object.target.as_str()).collect::<BTreeSet<_>>().len(),
            slides: objects.iter().map(|object| object.slide).collect::<BTreeSet<_>>().len(),
        }
    }

    pub fn embedded_media_slides(&self, kind: MediaKind) -> BTreeSet<u32> {
        self.media_objects
            .iter()
            .filter(|object| object.embedded && object.kind == kind)
            .map(|object| object.slide)
            .collect()
    }

    pub fn has_embedded_media(&self) -> bool {
        self.media_objects.iter().any(|object| object.embedded)
    }

    pub fn slide_animation(&self, slide: u32) -> Option<&SlideAnimationInfo> {
        self.slide_animations.get(&slide)
    }

    #[cfg(test)]
    pub fn has_dynamic_content(&self) -> bool {
        !self.animation_slides.is_empty()
            || !self.transition_slides.is_empty()
            || !self.media_objects.is_empty()
            || !self.external_dependencies.is_empty()
    }

    pub fn warnings(&self) -> Vec<&'static str> {
        let mut warnings = Vec::new();
        if !self.animation_slides.is_empty() {
            warnings.push("Презентация содержит анимации. Обычные пошаговые Native-анимации поддерживаются; Raster остаётся статическим, сложные триггеры и точная временная синхронизация не гарантируются");
        }
        if self.has_embedded_media() {
            warnings.push("Презентация содержит встроенный медиаконтент. В Native доступны Play/Pause/Resume/Stop/Restart по каждому объекту; Raster не воспроизводит медиа, громкость через COM во время показа не управляется, встроенное видео и точная временная синхронизация не гарантируются");
        }
        if !self.external_dependencies.is_empty() {
            warnings.push("Презентация использует внешние файлы. Передача PPTX на Agent не гарантирует доступность связанных материалов");
        }
        if !self.automatic_transition_slides.is_empty() {
            warnings.push("Обнаружены автоматические переходы. Возможна потеря согласованности группового показа");
        }
        if !self.transition_slides.is_empty() {
            warnings.push("Переходы между слайдами в Raster не воспроизводятся как в Native");
        }
        warnings
    }
}

#[derive(Clone, Debug)]
struct XmlAttribute {
    name: String,
    namespace: Option<String>,
    value: String,
}

#[derive(Clone, Debug)]
struct XmlNode {
    name: String,
    attributes: Vec<XmlAttribute>,
    children: Vec<XmlNode>,
}

impl XmlNode {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .map(|attribute| attribute.value.as_str())
    }

    fn descendants<'a>(&'a self, output: &mut Vec<&'a XmlNode>) {
        output.push(self);
        for child in &self.children {
            child.descendants(output);
        }
    }
}

#[derive(Clone, Debug)]
struct Relationship {
    id: String,
    kind: String,
    target: String,
    external: bool,
}

struct XmlBudget {
    remaining: u64,
}

pub fn analyze_pptx(source: &Path) -> Result<PptxAnalysis, String> {
    let file = std::fs::File::open(source).map_err(|error| format!("не удалось открыть PPTX: {error}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|_| "файл повреждён, зашифрован или не является PPTX".to_string())?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(format!("слишком много элементов ZIP (лимит {MAX_ZIP_ENTRIES})"));
    }
    let mut names = HashSet::with_capacity(archive.len());
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| format!("повреждённый ZIP-каталог: {error}"))?;
        let name = entry
            .name()
            .map_err(|error| format!("некорректное имя ZIP-элемента: {error}"))?;
        names.insert(name.into_owned());
    }
    let mut budget = XmlBudget {
        remaining: MAX_TOTAL_XML_BYTES,
    };
    let presentation = read_xml(&mut archive, "ppt/presentation.xml", &mut budget)?;
    let presentation_rels = read_relationships(
        &mut archive,
        "ppt/_rels/presentation.xml.rels",
        &mut budget,
        true,
    )?;
    let slide_rels = presentation_rels
        .values()
        .filter(|relationship| relationship.kind.ends_with("/slide") && !relationship.external)
        .map(|relationship| {
            normalize_part_target("ppt/presentation.xml", &relationship.target)
                .map(|target| (relationship.id.clone(), target))
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;

    let mut slide_parts = Vec::new();
    let mut ordered_nodes = Vec::new();
    presentation.descendants(&mut ordered_nodes);
    for node in ordered_nodes.into_iter().filter(|node| node.name == "sldId") {
        let relationship_id = node
            .attributes
            .iter()
            .find(|attribute| {
                attribute.name == "id"
                    && attribute.namespace.as_deref().is_some_and(is_relationship_namespace)
            })
            .map(|attribute| attribute.value.as_str())
            .ok_or_else(|| "у слайда в presentation.xml отсутствует relationship id".to_string())?;
        let slide_id = node
            .attributes
            .iter()
            .find(|attribute| attribute.name == "id" && attribute.namespace.is_none())
            .and_then(|attribute| attribute.value.parse::<u32>().ok())
            .filter(|id| *id > 0)
            .ok_or_else(|| "у слайда в presentation.xml отсутствует корректный slide id".to_string())?;
        let target = slide_rels
            .get(relationship_id)
            .ok_or_else(|| format!("relationship слайда {relationship_id} отсутствует или не является внутренним слайдом"))?;
        if !names.contains(target) {
            return Err(format!("внутренняя часть слайда отсутствует: {target}"));
        }
        slide_parts.push((target.clone(), slide_id));
    }
    if slide_parts.is_empty() {
        return Err("в презентации нет слайдов".into());
    }
    let slide_identities = slide_parts
        .iter()
        .enumerate()
        .map(|(index, (_, id))| SlideIdentity {
            id: *id,
            number: index as u32 + 1,
            hidden: false,
        })
        .collect::<Vec<_>>();
    let slides_by_part = slide_parts
        .iter()
        .zip(slide_identities.iter())
        .map(|((part, _), identity)| (part.clone(), *identity))
        .collect::<BTreeMap<_, _>>();

    let mut analysis = PptxAnalysis {
        slide_count: slide_parts.len(),
        slides: slide_identities,
        ..PptxAnalysis::default()
    };
    let mut dependency_keys = BTreeSet::new();
    let mut web_link_keys = BTreeSet::new();
    for (index, (slide_part, _)) in slide_parts.iter().enumerate() {
        let slide_number = u32::try_from(index + 1).map_err(|_| "слишком много слайдов")?;
        let slide = read_xml(&mut archive, slide_part, &mut budget)?;
        analysis.slides[index].hidden = slide
            .attribute("show")
            .is_some_and(|show| matches!(show, "0" | "false" | "off"));
        let rels_name = relationships_part_name(slide_part)?;
        let rels = read_relationships(&mut archive, &rels_name, &mut budget, false)?;
        let mut nodes = Vec::new();
        slide.descendants(&mut nodes);
        let referenced: BTreeSet<String> = nodes
            .iter()
            .flat_map(|node| node.attributes.iter())
            .filter(|attribute| {
                matches!(attribute.name.as_str(), "id" | "embed" | "link")
                    && !attribute.value.is_empty()
                    && attribute.namespace.as_deref().is_some_and(is_relationship_namespace)
            })
            .map(|attribute| attribute.value.clone())
            .collect();
        for id in &referenced {
            let relationship = rels
                .get(id)
                .ok_or_else(|| format!("на слайде {slide_number} отсутствует relationship {id}"))?;
            if !relationship.external {
                let target = normalize_part_target(slide_part, &relationship.target)?;
                if !names.contains(&target) {
                    return Err(format!(
                        "на слайде {slide_number} отсутствует внутренняя часть relationship {id}: {target}"
                    ));
                }
            }
        }

        inspect_slide_dynamics(&nodes, slide_number, &mut analysis);
        collect_media_objects(
            &slide,
            slide_part,
            slide_number,
            &rels,
            &referenced,
            source,
            &mut analysis,
            &mut dependency_keys,
        )?;
        analysis.interactive_regions.extend(interactive::collect_slide_regions(
            &slide,
            slide_part,
            analysis.slides[index],
            &rels,
            &slides_by_part,
        )?);
        analysis
            .interactive_triggers
            .extend(interactive::collect_slide_triggers(
                &slide,
                analysis.slides[index],
            ));
        analysis.embedded_media.extend(interactive::collect_slide_media(
            &slide,
            slide_part,
            analysis.slides[index],
            &rels,
        )?);

        for id in &referenced {
            let relationship = &rels[id];
            if !relationship.external {
                continue;
            }
            if is_media_relationship(&relationship.kind) {
                continue;
            }
            if relationship.kind.ends_with("/hyperlink") {
                if is_online_target(&relationship.target) {
                    let key = (Some(slide_number), relationship.target.clone());
                    if web_link_keys.insert(key) {
                        analysis.web_links.push(SlideTarget {
                            slide: Some(slide_number),
                            target: relationship.target.clone(),
                        });
                    }
                } else {
                    let kind = if is_presentation_target(&relationship.target) {
                        ExternalKind::PresentationLink
                    } else if has_extension(&relationship.target, &presentator_core::material::VIDEO_EXTS) {
                        ExternalKind::VideoLink
                    } else if has_extension(&relationship.target, &presentator_core::material::AUDIO_EXTS) {
                        ExternalKind::AudioLink
                    } else {
                        ExternalKind::OtherFile
                    };
                    add_external_dependency(
                        source,
                        Some(slide_number),
                        kind,
                        &relationship.target,
                        &mut analysis,
                        &mut dependency_keys,
                    );
                }
            } else {
                add_external_dependency(
                    source,
                    Some(slide_number),
                    ExternalKind::OtherFile,
                    &relationship.target,
                    &mut analysis,
                    &mut dependency_keys,
                );
            }
        }
    }
    analysis
        .external_dependencies
        .sort_by(|a, b| (a.slide, a.kind, &a.target, a.status).cmp(&(b.slide, b.kind, &b.target, b.status)));
    analysis
        .media_objects
        .sort_by(|a, b| (a.slide, a.kind, &a.target, a.embedded).cmp(&(b.slide, b.kind, &b.target, b.embedded)));
    analysis.web_links.sort_by(|a, b| (a.slide, &a.target).cmp(&(b.slide, &b.target)));
    Ok(analysis)
}

fn read_xml(
    archive: &mut zip::ZipArchive<std::fs::File>,
    name: &str,
    budget: &mut XmlBudget,
) -> Result<XmlNode, String> {
    let entry = archive
        .by_name(name)
        .map_err(|_| format!("в PPTX отсутствует или повреждена часть {name}"))?;
    if entry.size() > MAX_XML_BYTES {
        return Err(format!("XML {name} превышает безопасный лимит {MAX_XML_BYTES} байт"));
    }
    if budget.remaining < entry.size() {
        return Err("суммарный размер XML превышает безопасный лимит".into());
    }
    budget.remaining -= entry.size();
    let mut bytes = Vec::with_capacity(entry.size().min(MAX_XML_BYTES) as usize);
    entry
        .take(MAX_XML_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("не удалось прочитать XML {name}: {error}"))?;
    if bytes.len() as u64 > MAX_XML_BYTES {
        return Err(format!("XML {name} превышает безопасный лимит при распаковке"));
    }
    parse_xml(&bytes).map_err(|error| format!("некорректный XML {name}: {error}"))
}

fn parse_xml(bytes: &[u8]) -> Result<XmlNode, String> {
    let mut reader = NsReader::from_reader(bytes);
    reader.config_mut().trim_text(true);
    reader.config_mut().check_end_names = true;
    let mut buffer = Vec::new();
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root = None;
    let mut nodes = 0usize;
    loop {
        match reader
            .read_event_into(&mut buffer)
            .map_err(|error| error.to_string())?
        {
            Event::Start(start) => {
                if stack.len() >= MAX_XML_DEPTH {
                    return Err("превышена безопасная глубина XML".into());
                }
                nodes += 1;
                if nodes > MAX_XML_NODES {
                    return Err("превышено безопасное число XML-элементов".into());
                }
                stack.push(xml_node(&reader, start.name(), start.attributes())?);
            }
            Event::Empty(empty) => {
                nodes += 1;
                if nodes > MAX_XML_NODES {
                    return Err("превышено безопасное число XML-элементов".into());
                }
                let node = xml_node(&reader, empty.name(), empty.attributes())?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else if root.replace(node).is_some() {
                    return Err("в XML несколько корневых элементов".into());
                }
            }
            Event::End(_) => {
                let node = stack.pop().ok_or_else(|| "лишний закрывающий XML-элемент".to_string())?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else if root.replace(node).is_some() {
                    return Err("в XML несколько корневых элементов".into());
                }
            }
            Event::DocType(_) => {
                return Err("DTD и внешние XML entities не поддерживаются".into());
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    if !stack.is_empty() {
        return Err("незакрытый XML-элемент".into());
    }
    root.ok_or_else(|| "пустой XML".into())
}

fn xml_node(
    reader: &NsReader<&[u8]>,
    name: QName<'_>,
    attributes: quick_xml::events::attributes::Attributes<'_>,
) -> Result<XmlNode, String> {
    let (_, local) = reader.resolver().resolve_element(name);
    let mut parsed_attributes = Vec::new();
    for attribute in attributes {
        let attribute = attribute.map_err(|error| error.to_string())?;
        let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
        let namespace = match namespace {
            ResolveResult::Bound(namespace) => {
                Some(String::from_utf8_lossy(namespace.as_ref()).into_owned())
            }
            _ => None,
        };
        parsed_attributes.push(XmlAttribute {
            name: String::from_utf8_lossy(local.as_ref()).into_owned(),
            namespace,
            value: attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())
                .map_err(|error| error.to_string())?
                .into_owned(),
        });
    }
    Ok(XmlNode {
        name: local_name(local),
        attributes: parsed_attributes,
        children: Vec::new(),
    })
}

fn local_name(name: LocalName<'_>) -> String {
    String::from_utf8_lossy(name.as_ref()).into_owned()
}

fn read_relationships(
    archive: &mut zip::ZipArchive<std::fs::File>,
    name: &str,
    budget: &mut XmlBudget,
    required: bool,
) -> Result<BTreeMap<String, Relationship>, String> {
    if !archive.file_names().filter_map(|name| name.ok()).any(|candidate| candidate == name) {
        if required {
            return Err(format!("в PPTX отсутствует часть relationships {name}"));
        }
        return Ok(BTreeMap::new());
    }
    let root = read_xml(archive, name, budget)?;
    let mut relationships = BTreeMap::new();
    for node in root.children.iter().filter(|node| node.name == "Relationship") {
        let id = node.attribute("Id").ok_or_else(|| "relationship без Id".to_string())?;
        let kind = node.attribute("Type").ok_or_else(|| "relationship без Type".to_string())?;
        let target = node.attribute("Target").ok_or_else(|| "relationship без Target".to_string())?;
        if id.is_empty() || target.contains('\0') {
            return Err("некорректный relationship".into());
        }
        let relationship = Relationship {
            id: id.to_string(),
            kind: kind.to_string(),
            target: target.to_string(),
            external: node.attribute("TargetMode").is_some_and(|mode| mode.eq_ignore_ascii_case("external")),
        };
        if relationships.insert(id.to_string(), relationship).is_some() {
            return Err(format!("повторяющийся relationship Id={id}"));
        }
    }
    Ok(relationships)
}

fn relationships_part_name(part: &str) -> Result<String, String> {
    let (directory, file) = part
        .rsplit_once('/')
        .ok_or_else(|| "некорректный путь внутренней части PPTX".to_string())?;
    Ok(format!("{directory}/_rels/{file}.rels"))
}

fn normalize_part_target(owner: &str, target: &str) -> Result<String, String> {
    if target.contains('\0') || target.contains('\\') {
        return Err("небезопасный внутренний путь relationship".into());
    }
    let target = target.split(['?', '#']).next().unwrap_or(target);
    let decoded = percent_decode(target)?;
    let mut components = Vec::new();
    if !decoded.starts_with('/') {
        if let Some((directory, _)) = owner.rsplit_once('/') {
            components.extend(directory.split('/').filter(|part| !part.is_empty()).map(str::to_string));
        }
    }
    for component in decoded.split('/') {
        match component {
            "" | "." => {}
            ".." => {
                if components.pop().is_none() {
                    return Err("внутренний relationship выходит за корень PPTX".into());
                }
            }
            value => components.push(value.to_string()),
        }
    }
    if components.is_empty() {
        return Err("пустой внутренний relationship".into());
    }
    Ok(components.join("/"))
}

fn percent_decode(target: &str) -> Result<String, String> {
    let bytes = target.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err("некорректное percent-encoding в relationship".into());
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                .map_err(|_| "некорректное percent-encoding в relationship".to_string())?;
            let byte = u8::from_str_radix(hex, 16)
                .map_err(|_| "некорректное percent-encoding в relationship".to_string())?;
            output.push(byte);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).map_err(|_| "relationship не содержит корректный UTF-8".into())
}

fn is_relationship_namespace(namespace: &str) -> bool {
    namespace == RELATIONSHIPS_NS || namespace == STRICT_RELATIONSHIPS_NS
}

fn is_media_relationship(kind: &str) -> bool {
    kind.ends_with("/video") || kind.ends_with("/audio") || kind.ends_with("/media")
}

fn media_kind(relationship: &Relationship) -> MediaKind {
    if has_extension(&relationship.target, &presentator_core::material::VIDEO_EXTS) {
        MediaKind::Video
    } else if has_extension(&relationship.target, &presentator_core::material::AUDIO_EXTS) {
        MediaKind::Audio
    } else if relationship.kind.ends_with("/video") {
        MediaKind::Video
    } else if relationship.kind.ends_with("/audio") {
        MediaKind::Audio
    } else {
        MediaKind::Other
    }
}

fn is_media_container(name: &str) -> bool {
    matches!(name, "pic" | "graphicFrame" | "contentPart" | "oleObj" | "control")
}

fn collect_media_objects(
    slide: &XmlNode,
    slide_part: &str,
    slide_number: u32,
    relationships: &BTreeMap<String, Relationship>,
    referenced: &BTreeSet<String>,
    source: &Path,
    analysis: &mut PptxAnalysis,
    dependency_keys: &mut BTreeSet<(Option<u32>, ExternalKind, String, ExternalStatus)>,
) -> Result<(), String> {
    let mut handled = BTreeSet::new();
    collect_container_media(
        slide,
        slide_part,
        slide_number,
        relationships,
        referenced,
        source,
        analysis,
        dependency_keys,
        &mut handled,
    )?;

    let mut fallback = Vec::<(MediaKind, String, String)>::new();
    for id in referenced.difference(&handled) {
        let relationship = &relationships[id];
        if !is_media_relationship(&relationship.kind) {
            continue;
        }
        let target = if relationship.external {
            relationship.target.clone()
        } else {
            normalize_part_target(slide_part, &relationship.target)?
        };
        let key = (media_kind(relationship), target, relationship.id.clone());
        if !fallback.iter().any(|(kind, existing, _)| *kind == key.0 && *existing == key.1) {
            fallback.push(key);
        }
    }
    for (kind, target, id) in fallback {
        let relationship = &relationships[&id];
        analysis.media_objects.push(MediaObject {
            slide: slide_number,
            kind,
            target: target.clone(),
            embedded: !relationship.external,
        });
        if relationship.external {
            add_media_dependency(
                source,
                slide_number,
                relationship,
                analysis,
                dependency_keys,
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn collect_container_media(
    node: &XmlNode,
    slide_part: &str,
    slide_number: u32,
    relationships: &BTreeMap<String, Relationship>,
    referenced: &BTreeSet<String>,
    source: &Path,
    analysis: &mut PptxAnalysis,
    dependency_keys: &mut BTreeSet<(Option<u32>, ExternalKind, String, ExternalStatus)>,
    handled: &mut BTreeSet<String>,
) -> Result<(), String> {
    if is_media_container(&node.name) {
        let mut descendants = Vec::new();
        node.descendants(&mut descendants);
        let ids: BTreeSet<String> = descendants
            .iter()
            .flat_map(|child| child.attributes.iter())
            .filter(|attribute| {
                matches!(attribute.name.as_str(), "id" | "embed" | "link")
                    && attribute.namespace.as_deref().is_some_and(is_relationship_namespace)
                    && referenced.contains(&attribute.value)
            })
            .map(|attribute| attribute.value.clone())
            .collect();
        let mut objects = Vec::<(MediaKind, String, String)>::new();
        for id in ids {
            let relationship = &relationships[&id];
            if !is_media_relationship(&relationship.kind) {
                continue;
            }
            handled.insert(id.clone());
            let target = if relationship.external {
                relationship.target.clone()
            } else {
                normalize_part_target(slide_part, &relationship.target)?
            };
            let kind = media_kind(relationship);
            if !objects.iter().any(|(old_kind, old_target, _)| *old_kind == kind && *old_target == target) {
                objects.push((kind, target, id));
            }
        }
        for (kind, target, id) in objects {
            let relationship = &relationships[&id];
            analysis.media_objects.push(MediaObject {
                slide: slide_number,
                kind,
                target,
                embedded: !relationship.external,
            });
            if relationship.external {
                add_media_dependency(
                    source,
                    slide_number,
                    relationship,
                    analysis,
                    dependency_keys,
                );
            }
        }
        return Ok(());
    }
    for child in &node.children {
        collect_container_media(
            child,
            slide_part,
            slide_number,
            relationships,
            referenced,
            source,
            analysis,
            dependency_keys,
            handled,
        )?;
    }
    Ok(())
}

fn add_media_dependency(
    source: &Path,
    slide: u32,
    relationship: &Relationship,
    analysis: &mut PptxAnalysis,
    keys: &mut BTreeSet<(Option<u32>, ExternalKind, String, ExternalStatus)>,
) {
    let kind = match media_kind(relationship) {
        MediaKind::Video => ExternalKind::LinkedVideo,
        MediaKind::Audio => ExternalKind::LinkedAudio,
        MediaKind::Other => ExternalKind::LinkedMedia,
    };
    add_external_dependency(source, Some(slide), kind, &relationship.target, analysis, keys);
}

fn add_external_dependency(
    source: &Path,
    slide: Option<u32>,
    kind: ExternalKind,
    target: &str,
    analysis: &mut PptxAnalysis,
    keys: &mut BTreeSet<(Option<u32>, ExternalKind, String, ExternalStatus)>,
) {
    let status = if is_online_target(target) || (kind == ExternalKind::LinkedMedia && has_uri_scheme(target)) {
        ExternalStatus::Online
    } else {
        match resolve_local_target(source, target) {
            Ok(path) if path.is_file() => ExternalStatus::LocalExists,
            Ok(_) => ExternalStatus::Missing,
            Err(_) => ExternalStatus::Unresolvable,
        }
    };
    let status_kind = if status == ExternalStatus::Online {
        ExternalKind::Internet
    } else {
        kind
    };
    let key = (slide, status_kind, target.to_string(), status);
    if keys.insert(key) {
        analysis.external_dependencies.push(ExternalDependency {
            slide,
            kind: status_kind,
            target: target.to_string(),
            status,
        });
    }
}

fn is_online_target(target: &str) -> bool {
    let scheme = target.split(':').next().unwrap_or_default();
    matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "ftp" | "rtsp" | "mms")
}

fn has_uri_scheme(target: &str) -> bool {
    let Some((scheme, _)) = target.split_once(':') else {
        return false;
    };
    scheme.len() > 1
        && scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

fn target_without_query(target: &str) -> &str {
    target.split(['?', '#']).next().unwrap_or(target)
}

fn has_extension(target: &str, extensions: &'static [&'static str]) -> bool {
    Path::new(target_without_query(target))
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extensions.contains(&extension.to_ascii_lowercase().as_str()))
}

fn is_presentation_target(target: &str) -> bool {
    has_extension(target, &["ppt", "pptx", "pptm", "pps", "ppsx", "ppsm"])
}

pub fn resolve_local_target(source: &Path, target: &str) -> Result<PathBuf, String> {
    if target.is_empty() || target.contains('\0') || is_online_target(target) {
        return Err("не локальный путь".into());
    }
    let raw = target_without_query(target);
    let (path, windows_drive_or_unc) = if raw.starts_with("file:///") {
        (percent_decode(raw.strip_prefix("file:///").unwrap_or_default())?, true)
    } else if let Some(file) = raw.strip_prefix("file://") {
        (format!("//{}", percent_decode(file)?), true)
    } else if has_uri_scheme(raw) {
        return Err("неподдерживаемая URI-схема".into());
    } else {
        (percent_decode(raw)?, false)
    };
    if path.contains('\0') {
        return Err("путь содержит NUL".into());
    }
    let path = PathBuf::from(path);
    let absolute = windows_drive_or_unc
        || path.is_absolute()
        || raw.as_bytes().get(1) == Some(&b':')
        || raw.starts_with("\\\\")
        || raw.starts_with("//");
    if absolute {
        Ok(path)
    } else {
        source
            .parent()
            .map(|parent| parent.join(&path))
            .ok_or_else(|| "не удалось определить каталог PPTX".into())
    }
}

fn inspect_slide_dynamics(nodes: &[&XmlNode], slide: u32, analysis: &mut PptxAnalysis) {
    let mut info = SlideAnimationInfo {
        slide,
        estimated_steps: Some(0),
        confidence: AnimationConfidence::NoSequentialAnimations,
        ..SlideAnimationInfo::default()
    };
    let timing = nodes.iter().find(|node| node.name == "timing");
    if let Some(timing) = timing {
        let mut timing_nodes = Vec::new();
        timing.descendants(&mut timing_nodes);
        let effect_count = timing_nodes
            .iter()
            .filter(|node| {
                matches!(
                    node.name.as_str(),
                    "anim" | "animClr" | "animEffect" | "animMotion" | "animRot" | "animScale" | "cmd" | "set"
                )
            })
            .count();
        info.effect_count = effect_count;
        if effect_count > 0 {
            analysis.animation_slides.insert(slide);
        }
        for node in &timing_nodes {
            if node.name != "cond" {
                continue;
            }
            match node.attribute("evt").unwrap_or("") {
                "onNext" | "onPrev" => {
                    analysis.stepped_animation_slides.insert(slide);
                    info.has_on_click = true;
                }
                "onClick" => {
                    let mut targets = Vec::new();
                    node.descendants(&mut targets);
                    if targets.iter().any(|target| target.name == "spTgt") {
                        analysis.trigger_animation_slides.insert(slide);
                        info.has_triggers = true;
                    } else if targets.iter().any(|target| target.name == "sldTgt") {
                        analysis.stepped_animation_slides.insert(slide);
                        info.has_on_click = true;
                    }
                }
                "withPrev" | "afterPrev" | "onBegin" => {
                    analysis.automatic_animation_slides.insert(slide);
                    info.has_automatic = true;
                }
                _ => {}
            }
        }
        inspect_automatic_conditions(timing, false, &mut analysis.automatic_animation_slides, slide);
        info.has_automatic |= analysis.automatic_animation_slides.contains(&slide);
        if effect_count > 0 {
            info.estimated_steps = main_sequence_step_count(timing);
            info.confidence = if info.estimated_steps.is_some() {
                AnimationConfidence::Estimated
            } else {
                AnimationConfidence::Unknown
            };
            if info.estimated_steps == Some(0) {
                info.confidence = AnimationConfidence::NoSequentialAnimations;
            }
        } else {
            info.estimated_steps = Some(0);
            info.confidence = AnimationConfidence::NoSequentialAnimations;
        }
    }
    for transition in nodes.iter().filter(|node| node.name == "transition") {
        analysis.transition_slides.insert(slide);
        if transition
            .attribute("advTm")
            .is_some_and(|value| value.parse::<u64>().is_ok())
        {
            analysis.automatic_transition_slides.insert(slide);
        }
    }
    analysis.slide_animations.insert(slide, info);
}

fn first_descendant<'a>(node: &'a XmlNode, name: &str) -> Option<&'a XmlNode> {
    if node.name == name {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = first_descendant(child, name) {
            return Some(found);
        }
    }
    None
}

/// Число верхнеуровневых групп основной последовательности. Это именно
/// предполагаемое число нажатий, а не количество эффектов: withPrev/afterPrev
/// и триггеры входят в ту же группу. Точное значение подтверждает COM.
fn main_sequence_step_count(timing: &XmlNode) -> Option<u32> {
    let sequence = first_descendant(timing, "seq")?;
    let ctn = first_descendant(sequence, "cTn")?;
    let children = ctn.children.iter().find(|node| node.name == "childTnLst")?;
    let groups: Vec<&XmlNode> = children
        .children
        .iter()
        .filter(|node| node.name == "par")
        .collect();
    if groups.is_empty() {
        return Some(0);
    }
    let steps = groups
        .iter()
        .filter(|group| {
            let mut nodes = Vec::new();
            group.descendants(&mut nodes);
            nodes.iter().any(|node| {
                node.name == "cond"
                    && matches!(node.attribute("evt"), Some("onClick") | Some("onNext"))
                    && {
                        let mut targets = Vec::new();
                        node.descendants(&mut targets);
                        targets.iter().any(|target| target.name == "sldTgt")
                    }
            })
        })
        .count();
    // Если в структуре есть par-группы, но ни одна не содержит явного
    // sldTgt-условия, точная семантика неизвестна. Не выдаём ноль.
    if steps == 0 {
        None
    } else {
        u32::try_from(steps).ok()
    }
}

fn inspect_automatic_conditions(
    node: &XmlNode,
    inside_sequence: bool,
    slides: &mut BTreeSet<u32>,
    slide: u32,
) {
    let inside_sequence = inside_sequence || node.name == "seq";
    if node.name == "cond"
        && !inside_sequence
        && node.attribute("evt").is_none()
        && node.attribute("delay").is_some_and(|delay| delay.parse::<u64>().is_ok())
    {
        slides.insert(slide);
    }
    for child in &node.children {
        inspect_automatic_conditions(child, inside_sequence, slides, slide);
    }
}

#[cfg(any(test, feature = "test-fixtures"))]
pub mod fixtures {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn unique_prefix() -> String {
        static N: AtomicUsize = AtomicUsize::new(0);
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("{ms}_{}", N.fetch_add(1, Ordering::Relaxed))
    }

    #[derive(Clone)]
    pub struct TestSlide {
        pub part: String,
        pub xml: String,
        pub rels: Vec<(String, String, String, bool)>,
    }

    impl TestSlide {
        pub fn new(part: &str) -> Self {
            Self {
                part: part.to_string(),
                xml: "<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"/>".into(),
                rels: Vec::new(),
            }
        }

        pub fn with_xml(mut self, xml: &str) -> Self {
            self.xml = xml.to_string();
            self
        }

        pub fn rel(mut self, id: &str, kind: &str, target: &str, external: bool) -> Self {
            self.rels.push((id.to_string(), kind.to_string(), target.to_string(), external));
            self
        }
    }

    pub fn write_pptx(path: &Path, slides: &[TestSlide]) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("ppt/presentation.xml", options).unwrap();
        let slide_ids = slides
            .iter()
            .enumerate()
            .map(|(index, _)| format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 256 + index, index + 1))
            .collect::<String>();
        zip.write_all(
            format!(
                "<p:presentation xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><p:sldIdLst>{slide_ids}</p:sldIdLst></p:presentation>"
            )
            .as_bytes(),
        )
        .unwrap();
        zip.start_file("ppt/_rels/presentation.xml.rels", options).unwrap();
        let rels = slides
            .iter()
            .enumerate()
            .map(|(index, slide)| {
                format!(
                    "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"../{}\"/>",
                    index + 1,
                    slide.part
                )
            })
            .collect::<String>();
        zip.write_all(format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>").as_bytes()).unwrap();
        for slide in slides {
            zip.start_file(&slide.part, options).unwrap();
            zip.write_all(slide.xml.as_bytes()).unwrap();
            if !slide.rels.is_empty() {
                let rels_name = relationships_part_name(&slide.part).unwrap();
                zip.start_file(rels_name, options).unwrap();
                let rels = slide
                    .rels
                    .iter()
                    .map(|(id, kind, target, external)| {
                        format!(
                            "<Relationship Target=\"{target}\" Type=\"{kind}\" Id=\"{id}\"{}/>",
                            if *external { " TargetMode=\"External\"" } else { "" }
                        )
                    })
                    .collect::<String>();
                zip.write_all(format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>").as_bytes()).unwrap();
            }
        }
        zip.finish().unwrap();
    }

    pub fn media_slide(references: &str) -> TestSlide {
        TestSlide::new("ppt/slides/slide1.xml").with_xml(&format!(
            "<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><p:cSld><p:spTree>{references}</p:spTree></p:cSld></p:sld>"
        ))
    }

    pub fn video_pic(link_id: &str, embed_id: Option<&str>) -> String {
        let embed = embed_id
            .map(|id| format!("<p14:media xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" r:embed=\"{id}\"/>"))
            .unwrap_or_default();
        format!("<p:pic><p:nvPicPr><p:nvPr><a:videoFile r:link=\"{link_id}\"/></p:nvPr></p:nvPicPr><p:blipFill><a:blip>{embed}</a:blip></p:blipFill></p:pic>")
    }

    pub fn scratch(tag: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "presentator_pptx_analysis_{tag}_{}",
            unique_prefix()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }
}


#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use presentator_core::interactive::{
        ExternalLinkKind, HyperlinkTarget, HyperlinkTrigger, TextFragmentIdentity,
    };
    use std::io::Write;

    fn slide_with_body(body: &str) -> TestSlide {
        TestSlide::new("ppt/slides/slide1.xml").with_xml(&format!(
            "<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">{body}</p:sld>"
        ))
    }

    fn animation(condition: &str) -> TestSlide {
        slide_with_body(&format!(
            "<p:timing><p:tnLst><p:par><p:cTn><p:stCondLst>{condition}</p:stCondLst><p:childTnLst><p:par><p:cTn><p:childTnLst><p:anim/></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
        ))
    }

    fn add_entry(path: &Path, name: &str, bytes: &[u8]) {
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path).unwrap();
        let mut zip = zip::ZipWriter::new_append(file).unwrap();
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn static_presentation_has_no_false_dynamic_content() {
        let dir = scratch("static");
        let path = dir.join("static.pptx");
        write_pptx(&path, &[TestSlide::new("ppt/slides/slide1.xml")]);
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.slide_count, 1);
        assert!(!analysis.has_dynamic_content());
        assert!(analysis.warnings().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn animation_map_estimates_click_groups_not_effect_count() {
        let dir = scratch("animation-map");
        let path = dir.join("map.pptx");
        let timing = "<p:timing><p:tnLst><p:par><p:cTn><p:childTnLst><p:seq><p:cTn><p:childTnLst>\
            <p:par><p:cTn><p:stCondLst><p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:stCondLst><p:childTnLst><p:anim/><p:animEffect/></p:childTnLst></p:cTn></p:par>\
            <p:par><p:cTn><p:stCondLst><p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:stCondLst><p:childTnLst><p:anim/></p:childTnLst></p:cTn></p:par>\
            <p:par><p:cTn><p:stCondLst><p:cond evt=\"afterPrev\" delay=\"0\"/></p:stCondLst><p:childTnLst><p:anim/></p:childTnLst></p:cTn></p:par>\
            </p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        write_pptx(
            &path,
            &[
                slide_with_body(timing),
                TestSlide::new("ppt/slides/slide2.xml"),
            ],
        );
        let analysis = analyze_pptx(&path).unwrap();
        let first = analysis.slide_animation(1).unwrap();
        assert_eq!(first.effect_count, 4);
        assert_eq!(first.estimated_steps, Some(2), "две группы нажатий");
        assert_eq!(first.confidence, AnimationConfidence::Estimated);
        assert!(first.has_on_click);
        assert!(first.has_automatic);
        let second = analysis.slide_animation(2).unwrap();
        assert_eq!(second.estimated_steps, Some(0));
        assert_eq!(
            second.confidence,
            AnimationConfidence::NoSequentialAnimations
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stepped_animation_is_detected_without_claiming_step_count() {
        let dir = scratch("steps");
        let path = dir.join("steps.pptx");
        write_pptx(
            &path,
            &[slide_with_body(
                "<p:timing><p:seq><p:nextCondLst><p:cond evt=\"onNext\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst><p:childTnLst><p:anim/></p:childTnLst></p:seq></p:timing>",
            )],
        );
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.animation_slides, BTreeSet::from([1]));
        assert_eq!(analysis.stepped_animation_slides, BTreeSet::from([1]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn automatic_animation_conditions_are_detected() {
        let dir = scratch("automatic-animation");
        let path = dir.join("automatic.pptx");
        write_pptx(&path, &[animation("<p:cond delay=\"0\"/>")]);
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.animation_slides, BTreeSet::from([1]));
        assert_eq!(analysis.automatic_animation_slides, BTreeSet::from([1]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn trigger_animation_is_separate_from_stepped_animation() {
        let dir = scratch("trigger");
        let path = dir.join("trigger.pptx");
        write_pptx(
            &path,
            &[animation(
                "<p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"42\"/></p:tgtEl></p:cond>",
            )],
        );
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.trigger_animation_slides, BTreeSet::from([1]));
        assert!(!analysis.stepped_animation_slides.contains(&1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn slide_transition_and_automatic_advance_are_separate() {
        let dir = scratch("transitions");
        let path = dir.join("transitions.pptx");
        write_pptx(
            &path,
            &[
                slide_with_body("<p:transition><p:fade/></p:transition>"),
                TestSlide::new("ppt/slides/slide2.xml")
                    .with_xml("<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:transition advTm=\"2500\"/></p:sld>"),
            ],
        );
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.transition_slides, BTreeSet::from([1, 2]));
        assert_eq!(analysis.automatic_transition_slides, BTreeSet::from([2]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn embedded_video_is_counted_once_for_duplicate_media_relationships() {
        let dir = scratch("embedded-video");
        let path = dir.join("video.pptx");
        write_pptx(
            &path,
            &[media_slide(&video_pic("rId1", Some("rId2")))
                .rel("rId1", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video", "../media/media1.mp4", false)
                .rel("rId2", "http://schemas.microsoft.com/office/2007/relationships/media", "../media/media1.mp4", false)],
        );
        add_entry(&path, "ppt/media/media1.mp4", b"not read by analyzer");
        let analysis = analyze_pptx(&path).unwrap();
        let summary = analysis.embedded_media(MediaKind::Video);
        assert_eq!((summary.objects, summary.unique_files, summary.slides), (1, 1, 1));
        assert!(analysis.external_dependencies.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn embedded_audio_is_not_confused_with_video() {
        let dir = scratch("embedded-audio");
        let path = dir.join("audio.pptx");
        write_pptx(
            &path,
            &[media_slide(&video_pic("rId1", Some("rId2")))
                .rel(
                    "rId1",
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/audio",
                    "../media/sound.wav",
                    false,
                )
                .rel(
                    "rId2",
                    "http://schemas.microsoft.com/office/2007/relationships/media",
                    "../media/sound.wav",
                    false,
                )],
        );
        add_entry(&path, "ppt/media/sound.wav", b"audio");
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.embedded_media(MediaKind::Audio).objects, 1);
        assert_eq!(analysis.embedded_media(MediaKind::Video).objects, 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_video_objects_on_one_slide_have_object_file_and_slide_counts() {
        let dir = scratch("two-videos");
        let path = dir.join("two.pptx");
        let pictures = format!("{}{}", video_pic("rId1", None), video_pic("rId2", None));
        write_pptx(
            &path,
            &[media_slide(&pictures)
                .rel("rId1", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video", "../media/a.mp4", false)
                .rel("rId2", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video", "../media/b.mp4", false)],
        );
        add_entry(&path, "ppt/media/a.mp4", b"a");
        add_entry(&path, "ppt/media/b.mp4", b"b");
        let summary = analyze_pptx(&path).unwrap().embedded_media(MediaKind::Video);
        assert_eq!((summary.objects, summary.unique_files, summary.slides), (2, 2, 1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_video_file_on_two_slides_is_one_unique_file_and_two_objects() {
        let dir = scratch("shared-video");
        let path = dir.join("shared.pptx");
        let first = media_slide(&video_pic("rId1", None)).rel(
            "rId1",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video",
            "../media/shared.mp4",
            false,
        );
        let second = TestSlide {
            part: "ppt/slides/slide2.xml".into(),
            ..media_slide(&video_pic("rId1", None))
        }
        .rel(
            "rId1",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video",
            "../media/shared.mp4",
            false,
        );
        write_pptx(&path, &[first, second]);
        add_entry(&path, "ppt/media/shared.mp4", b"shared");
        let summary = analyze_pptx(&path).unwrap().embedded_media(MediaKind::Video);
        assert_eq!((summary.objects, summary.unique_files, summary.slides), (2, 1, 2));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unreferenced_media_files_are_not_reported_as_video_objects() {
        let dir = scratch("orphan-media");
        let path = dir.join("orphan.pptx");
        write_pptx(&path, &[TestSlide::new("ppt/slides/slide1.xml")]);
        add_entry(&path, "ppt/media/unused.mp4", b"unused");
        assert!(analyze_pptx(&path).unwrap().media_objects.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn local_external_video_with_cyrillic_spaces_and_xml_escapes_exists() {
        let dir = scratch("external-exists");
        let path = dir.join("deck.pptx");
        std::fs::write(dir.join("ролик 1.mp4"), b"video").unwrap();
        write_pptx(
            &path,
            &[media_slide(&video_pic("rId1", None)).rel(
                "rId1",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video",
                "%D1%80%D0%BE%D0%BB%D0%B8%D0%BA%201.mp4",
                true,
            )],
        );
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.external_dependencies[0].status, ExternalStatus::LocalExists);
        assert_eq!(analysis.external_dependencies[0].kind, ExternalKind::LinkedVideo);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_external_video_is_distinct_from_existing_one() {
        let dir = scratch("external-missing");
        let path = dir.join("deck.pptx");
        write_pptx(
            &path,
            &[media_slide(&video_pic("rId1", None)).rel(
                "rId1",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video",
                "../нет%20такого.mp4",
                true,
            )],
        );
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.external_dependencies[0].status, ExternalStatus::Missing);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn external_audio_is_reported_as_linked_audio() {
        let dir = scratch("external-audio");
        let path = dir.join("deck.pptx");
        write_pptx(
            &path,
            &[media_slide(&video_pic("rId1", None)).rel(
                "rId1",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/audio",
                "sound.wav",
                true,
            )],
        );
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.external_dependencies[0].kind, ExternalKind::LinkedAudio);
        assert_eq!(analysis.external_dependencies[0].status, ExternalStatus::Missing);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn internet_video_is_not_opened_or_treated_as_local_file() {
        let dir = scratch("internet-video");
        let path = dir.join("deck.pptx");
        write_pptx(
            &path,
            &[media_slide(&video_pic("rId1", None)).rel(
                "rId1",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video",
                "https://example.invalid/video.mp4",
                true,
            )],
        );
        let dependency = analyze_pptx(&path).unwrap().external_dependencies.remove(0);
        assert_eq!(dependency.kind, ExternalKind::Internet);
        assert_eq!(dependency.status, ExternalStatus::Online);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn hyperlink_slide(target: &str) -> TestSlide {
        media_slide("<p:sp><p:txBody><a:p xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:r><a:rPr><a:hlinkClick r:id=\"rId1\"/></a:rPr></a:r></a:p></p:txBody></p:sp>")
            .rel(
                "rId1",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
                target,
                true,
            )
    }

    #[test]
    fn hyperlink_to_presentation_is_not_embedded_media() {
        let dir = scratch("presentation-link");
        let path = dir.join("deck.pptx");
        write_pptx(&path, &[hyperlink_slide("other.pptx")]);
        let analysis = analyze_pptx(&path).unwrap();
        assert!(analysis.media_objects.is_empty());
        assert_eq!(analysis.external_dependencies[0].kind, ExternalKind::PresentationLink);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hyperlink_to_mp4_is_not_embedded_or_linked_video_object() {
        let dir = scratch("video-link");
        let path = dir.join("deck.pptx");
        write_pptx(&path, &[hyperlink_slide("clip.mp4")]);
        let analysis = analyze_pptx(&path).unwrap();
        assert!(analysis.media_objects.is_empty());
        assert_eq!(analysis.external_dependencies[0].kind, ExternalKind::VideoLink);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ordinary_website_link_does_not_create_external_file_warning() {
        let dir = scratch("web-link");
        let path = dir.join("deck.pptx");
        write_pptx(&path, &[hyperlink_slide("https://example.com")]);
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.web_links.len(), 1);
        assert!(analysis.external_dependencies.is_empty());
        assert!(analysis.warnings().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn presentation_order_not_slide_file_number_defines_reported_slide() {
        let dir = scratch("slide-order");
        let path = dir.join("order.pptx");
        let first = TestSlide::new("ppt/slides/slide9.xml");
        let second = TestSlide::new("ppt/slides/slide2.xml")
            .with_xml("<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:transition/></p:sld>");
        write_pptx(&path, &[first, second]);
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.slide_count, 2);
        assert_eq!(analysis.transition_slides, BTreeSet::from([2]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn alternate_xml_prefixes_and_attribute_order_are_supported() {
        let dir = scratch("namespaces");
        let path = dir.join("namespaces.pptx");
        let slide = TestSlide::new("ppt/slides/slide1.xml")
            .with_xml("<q:sld xmlns:q=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:z=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><q:timing><q:cond delay=\"5\"/><q:anim/></q:timing></q:sld>");
        write_pptx(&path, &[slide]);
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.animation_slides, BTreeSet::from([1]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_presentation_is_an_error_not_an_empty_success() {
        let dir = scratch("corrupt");
        let path = dir.join("broken.pptx");
        std::fs::write(&path, b"not a zip").unwrap();
        assert!(analyze_pptx(&path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_relationship_is_an_error() {
        let dir = scratch("missing-rel");
        let path = dir.join("broken.pptx");
        write_pptx(&path, &[media_slide(&video_pic("rIdMissing", None))]);
        assert!(analyze_pptx(&path).unwrap_err().contains("rIdMissing"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn oversized_xml_is_rejected_before_decompression() {
        let dir = scratch("oversized");
        let path = dir.join("oversized.pptx");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        zip.start_file("ppt/presentation.xml", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"<p>").unwrap();
        std::io::copy(&mut std::io::repeat(b'x').take(MAX_XML_BYTES + 1), &mut zip).unwrap();
        zip.write_all(b"</p>").unwrap();
        zip.finish().unwrap();
        let error = analyze_pptx(&path).unwrap_err();
        assert!(error.contains("лимит"), "{error}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn doctype_and_entity_expansion_are_rejected() {
        let error = parse_xml(b"<!DOCTYPE x [<!ENTITY a 'aaaa'>]><x a='&a;'/>").unwrap_err();
        assert!(error.contains("DTD"));
    }

    #[test]
    fn unsafe_external_uri_is_reported_as_unresolvable() {
        let dir = scratch("bad-uri");
        let path = dir.join("deck.pptx");
        write_pptx(&path, &[media_slide(&video_pic("rId1", None)).rel(
            "rId1",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video",
            "file:///D:/bad%Q0.mp4",
            true,
        )]);
        assert_eq!(
            analyze_pptx(&path).unwrap().external_dependencies[0].status,
            ExternalStatus::Unresolvable
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn file_uri_unc_path_is_resolved_without_opening_it() {
        let path = resolve_local_target(
            Path::new("D:/decks/deck.pptx"),
            "file://server/shared%20media/clip.mp4",
        )
        .unwrap();
        assert_eq!(path, PathBuf::from("//server/shared media/clip.mp4"));
    }

    #[test]
    fn empty_relationship_attribute_is_not_a_missing_reference() {
        let dir = scratch("empty-embed");
        let path = dir.join("empty.pptx");
        write_pptx(
            &path,
            &[TestSlide::new("ppt/slides/slide1.xml").with_xml(
                "<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><a:blip r:embed=\"\"/></p:sld>",
            )],
        );
        assert_eq!(analyze_pptx(&path).unwrap().slide_count, 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn malformed_slide_xml_is_an_error() {
        let dir = scratch("malformed-xml");
        let path = dir.join("broken.pptx");
        write_pptx(
            &path,
            &[TestSlide::new("ppt/slides/slide1.xml").with_xml("<p:sld><p:broken></p:sld>")],
        );
        assert!(analyze_pptx(&path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_internal_media_part_is_an_error() {
        let dir = scratch("missing-media");
        let path = dir.join("broken.pptx");
        write_pptx(
            &path,
            &[media_slide(&video_pic("rId1", None)).rel(
                "rId1",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video",
                "../media/missing.mp4",
                false,
            )],
        );
        assert!(analyze_pptx(&path).unwrap_err().contains("missing.mp4"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn excessive_zip_entry_count_is_rejected() {
        let dir = scratch("zip-entries");
        let path = dir.join("entries.pptx");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for index in 0..=MAX_ZIP_ENTRIES {
            zip.start_file(format!("entry-{index}"), zip::write::SimpleFileOptions::default()).unwrap();
        }
        zip.finish().unwrap();
        assert!(analyze_pptx(&path).unwrap_err().contains("слишком много"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn internal_shape_link_has_slide_scoped_native_identity() {
        let dir = scratch("shape-link-identity");
        let path = dir.join("shape.pptx");
        let shape = |relationship: &str| {
            format!(
                "<p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"7\" name=\"button\"><a:hlinkClick xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" r:id=\"{relationship}\" action=\"ppaction://hlinksldjump\"/></p:cNvPr></p:nvSpPr></p:sp></p:spTree></p:cSld>"
            )
        };
        write_pptx(
            &path,
            &[
                TestSlide::new("ppt/slides/slide1.xml")
                    .with_xml(&format!("<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">{}</p:sld>", shape("rIdJump")))
                    .rel("rIdJump", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide", "slide2.xml", false),
                TestSlide::new("ppt/slides/slide2.xml")
                    .with_xml(&format!("<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">{}</p:sld>", shape("rIdBack")))
                    .rel("rIdBack", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide", "slide1.xml", false),
            ],
        );
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.interactive_regions.len(), 2);
        let first = &analysis.interactive_regions[0];
        assert_eq!(first.id.shape_id, 7);
        assert_eq!(first.id.slide_id, 256);
        assert_eq!(first.id.slide_number, 1);
        assert_eq!(first.id.action.relationship_id.as_deref(), Some("rIdJump"));
        assert_eq!(first.id.action.trigger, HyperlinkTrigger::Click);
        assert_eq!(first.target, HyperlinkTarget::Slide { slide_id: 257, slide_number: 2 });
        assert_ne!(first.id, analysis.interactive_regions[1].id);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn text_links_keep_paragraph_run_and_hover_identity() {
        let dir = scratch("text-link-identity");
        let path = dir.join("text.pptx");
        let xml = "<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><p:cSld><p:spTree><p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"40\" name=\"group\"/></p:nvGrpSpPr><p:sp><p:nvSpPr><p:cNvPr id=\"9\" name=\"text\"/></p:nvSpPr><p:txBody><a:p><a:r><a:rPr><a:hlinkClick r:id=\"rIdOne\"/></a:rPr><a:t>one</a:t></a:r><a:r><a:rPr><a:hlinkClick r:id=\"rIdTwo\" action=\"ppaction://hlinkshowjump?jump=lastslideviewed\"/></a:rPr><a:t>two</a:t></a:r></a:p><a:p><a:r><a:rPr><a:hlinkHover r:id=\"rIdOne\"/></a:rPr><a:t>hover</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>";
        write_pptx(
            &path,
            &[TestSlide::new("ppt/slides/slide1.xml")
                .with_xml(xml)
                .rel("rIdOne", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", "https://example.com/one", true)
                .rel("rIdTwo", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", "", true)],
        );
        let analysis = analyze_pptx(&path).unwrap();
        assert_eq!(analysis.interactive_regions.len(), 3);
        let first = &analysis.interactive_regions[0];
        assert_eq!(first.id.shape_id, 9);
        assert_eq!(first.id.action.text, Some(TextFragmentIdentity { paragraph_index: 0, run_index: 0 }));
        assert_eq!(first.target, HyperlinkTarget::External {
            target: "https://example.com/one".into(),
            classification: ExternalLinkKind::Http,
        });
        let second = &analysis.interactive_regions[1];
        assert_eq!(second.id.action.text, Some(TextFragmentIdentity { paragraph_index: 0, run_index: 1 }));
        assert_eq!(second.target, HyperlinkTarget::LastViewedSlide);
        assert_ne!(first.id, second.id);
        let hover = &analysis.interactive_regions[2];
        assert_eq!(hover.id.action.trigger, HyperlinkTrigger::Hover);
        assert_eq!(hover.id.action.text, Some(TextFragmentIdentity { paragraph_index: 1, run_index: 0 }));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hyperlink_action_verbs_are_not_confused_with_semantic_navigation() {
        let dir = scratch("action-verbs");
        let path = dir.join("actions.pptx");
        let verbs = [
            ("firstslide", HyperlinkTarget::FirstSlide),
            ("lastslide", HyperlinkTarget::LastSlide),
            ("nextslide", HyperlinkTarget::NextSlide),
            ("previousslide", HyperlinkTarget::PreviousSlide),
            ("lastslideviewed", HyperlinkTarget::LastViewedSlide),
            ("endshow", HyperlinkTarget::Unsupported),
        ];
        let shapes = verbs
            .iter()
            .enumerate()
            .map(|(index, (verb, _))| format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{}\" name=\"action\"><a:hlinkClick action=\"ppaction://hlinkshowjump?jump={verb}\"/></p:cNvPr></p:nvSpPr></p:sp>", index + 2))
            .collect::<String>();
        write_pptx(
            &path,
            &[TestSlide::new("ppt/slides/slide1.xml").with_xml(&format!("<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld></p:sld>"))],
        );
        let analysis = analyze_pptx(&path).unwrap();
        let actual = analysis.interactive_regions.iter().map(|region| region.target.clone()).collect::<Vec<_>>();
        assert_eq!(actual, verbs.into_iter().map(|(_, target)| target).collect::<Vec<_>>());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hidden_slide_and_external_target_classification_are_metadata_only() {
        let dir = scratch("hidden-external-links");
        let path = dir.join("hidden.pptx");
        let xml = "<p:sld show=\"0\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"file\"><a:hlinkClick r:id=\"rIdFile\" action=\"ppaction://hlinkfile\"/></p:cNvPr></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"5\" name=\"network\"><a:hlinkClick r:id=\"rIdNetwork\"/></p:cNvPr></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"6\" name=\"script\"><a:hlinkClick r:id=\"rIdScript\"/></p:cNvPr></p:nvSpPr></p:sp></p:spTree></p:cSld></p:sld>";
        write_pptx(
            &path,
            &[TestSlide::new("ppt/slides/slide1.xml")
                .with_xml(xml)
                .rel("rIdFile", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", "other.pptx", true)
                .rel("rIdNetwork", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", "\\\\server\\share\\file.txt", true)
                .rel("rIdScript", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", "javascript:alert(1)", true)],
        );
        let analysis = analyze_pptx(&path).unwrap();
        assert!(analysis.slides[0].hidden);
        let classes = analysis.interactive_regions.iter().map(|region| match region.target {
            HyperlinkTarget::External { classification, .. } => classification,
            _ => ExternalLinkKind::Unsupported,
        }).collect::<Vec<_>>();
        assert_eq!(classes, [ExternalLinkKind::ExternalPresentation, ExternalLinkKind::NetworkPath, ExternalLinkKind::Unsupported]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore]
    fn real_pptx_analysis_smoke() {
        let files = std::env::var("TEST_PPTX").expect("TEST_PPTX = пути PPTX через ;");
        for file in files.split(';').filter(|file| !file.is_empty()) {
            let path = PathBuf::from(file);
            let before = std::fs::read(&path).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().to_ascii_lowercase();
            let result = analyze_pptx(&path);
            if name == "hyperlinks-invalid-relationship.pptx" {
                let error = result.expect_err("malformed hyperlink relationship must be rejected");
                assert!(error.contains("rIdMissingHyperlink"), "{error}");
                println!("{}: malformed_relationship=rejected", path.display());
                assert_eq!(std::fs::read(&path).unwrap(), before);
                continue;
            }
            let analysis = result.unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            assert_eq!(std::fs::read(&path).unwrap(), before);
            match name.as_str() {
                "hyperlinks-regions.pptx" => {
                    for region in &analysis.interactive_regions {
                        println!(
                            "HYPERLINK_REGION slide={} slide_id={} shape={} source_index={} rel={:?} action={} text={:?} occurrence={} target={:?}",
                            region.id.slide_number,
                            region.id.slide_id,
                            region.id.shape_id,
                            region.source_shape_index,
                            region.id.action.relationship_id,
                            region.id.action.action,
                            region.id.action.text,
                            region.id.action.occurrence,
                            region.target
                        );
                    }
                    assert_eq!(analysis.interactive_regions.len(), 21);
                    assert!(analysis.slides[1].hidden);
                    assert_eq!(analysis.interactive_regions.iter().filter(|region| region.id.action.text.is_some()).count(), 2);
                    for target in [
                        HyperlinkTarget::FirstSlide,
                        HyperlinkTarget::LastSlide,
                        HyperlinkTarget::NextSlide,
                        HyperlinkTarget::PreviousSlide,
                        HyperlinkTarget::LastViewedSlide,
                    ] {
                        assert!(analysis.interactive_regions.iter().any(|region| region.target == target), "{target:?}");
                    }
                    let mut shape_slides = BTreeMap::<u32, BTreeSet<u32>>::new();
                    for region in &analysis.interactive_regions {
                        shape_slides.entry(region.id.shape_id).or_default().insert(region.id.slide_number);
                    }
                    assert!(shape_slides.values().any(|slides| slides.len() > 1));
                }
                "hyperlinks-animation.pptx" => {
                    assert_eq!(analysis.interactive_regions.len(), 2);
                    assert!(analysis.animation_slides.contains(&1));
                }
                "hyperlinks-external.pptx" => {
                    let classes = analysis.interactive_regions.iter().filter_map(|region| match region.target {
                        HyperlinkTarget::External { classification, .. } => Some(classification),
                        _ => None,
                    }).collect::<BTreeSet<_>>();
                    assert_eq!(classes, BTreeSet::from([
                        ExternalLinkKind::Http,
                        ExternalLinkKind::LocalFile,
                        ExternalLinkKind::NetworkPath,
                        ExternalLinkKind::Unsupported,
                    ]));
                }
                _ => {}
            }
            println!(
                "{}: slides={} animations={:?} transitions={:?} media={:?} external={:?} interactive_regions={}",
                path.display(),
                analysis.slide_count,
                analysis.animation_slides,
                analysis.transition_slides,
                analysis.media_objects,
                analysis.external_dependencies,
                analysis.interactive_regions.len()
            );
        }
    }
}
