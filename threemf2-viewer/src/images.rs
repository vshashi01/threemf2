//! The image files of a package.

use std::collections::HashSet;

use threemf2::model::domain::material::{Texture2D, TextureContentType};
use threemf2::model::domain::model::Model;
use threemf2::model::domain::types::{PathResource, ResourceId};
use threemf2::package::domain::relationship::{Relationship, RelationshipType, Relationships};

use crate::Error;
use crate::editor::Editor;
use crate::error::problem;
use crate::places::find_model;

pub(crate) const TEXTURE_TYPE: &str =
    "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dtexture";

impl Editor<'_> {
    /// Adds an image that a model part uses, and returns its path. That is another one if `path` is taken.
    pub(crate) fn add_image(
        &mut self,
        part: &Option<PathResource>,
        path: &PathResource,
        bytes: &[u8],
        relationship_type: RelationshipType,
    ) -> Result<PathResource, Error> {
        let file = self.relationships_file(part)?;
        let own = self.package.relationships.get(&file);
        // Another model part may use the same path, but a part can only be written for one of them
        let is_own = own.is_some_and(|own| own.relationships.iter().any(|r| r.target == *path));
        if is_own && self.package.unknown_parts.get(path).map(Vec::as_slice) == Some(bytes) {
            return Ok(path.clone());
        }

        let taken = self.taken_paths();
        let text = path.as_str();
        let dot = text.rfind('.').filter(|dot| !text[*dot..].contains('/'));
        let (name, extension) = text.split_at(dot.unwrap_or(text.len()));
        let mut names = (1..).map(|number| match number {
            1 => text.to_string(),
            number => format!("{name}-{number}{extension}"),
        });
        let free = names.find(|name| !taken.contains(&name.to_ascii_lowercase()));
        let Some(Ok(new)) = free.map(PathResource::try_from) else {
            return problem(format!("there is no free path for the image {path}"));
        };

        let old = own.cloned();
        let mut relationships = old.clone().unwrap_or(Relationships {
            relationships: Vec::new(),
        });
        let entries = &mut relationships.relationships;
        let mut ids = (1..).map(|number| format!("import{number}"));
        let id = ids.find(|id| entries.iter().all(|entry| *entry.id != **id));
        entries.push(Relationship {
            id: id.unwrap_or_default().into(),
            target: new.clone(),
            relationship_type,
        });
        self.package
            .relationships
            .insert(file.clone(), relationships);
        self.package
            .unknown_parts
            .insert(new.clone(), bytes.to_vec());
        let added = new.clone();
        self.undo.push(Box::new(move |package| {
            package.unknown_parts.remove(&added);
            match old {
                Some(old) => package.relationships.insert(file, old),
                None => package.relationships.remove(&file),
            };
        }));
        Ok(new)
    }

    /// Removes an image that a model part does not use anymore. It stays if something else may need it.
    pub(crate) fn remove_unused_image(
        &mut self,
        part: &Option<PathResource>,
        path: &PathResource,
    ) -> Result<(), Error> {
        let uses = |model: &Model| {
            let resources = &model.resources;
            resources.texture2d.iter().any(|t| t.path == *path)
                || resources.displacement2d.iter().any(|i| i.path == *path)
        };
        let is_used = find_model(self.package, part.as_ref()).is_none_or(uses);
        // Files can leave the relationships of other model parts out
        let is_used_elsewhere =
            uses(&self.package.root) || self.package.sub_models.values().any(uses);
        let file = self.relationships_file(part)?;
        let Some(own) = self
            .package
            .relationships
            .get_mut(&file)
            .filter(|_| !is_used)
        else {
            return Ok(());
        };
        let old = own.clone();
        let is_texture = |relationship: &Relationship| {
            relationship.target == *path
                && matches!(&relationship.relationship_type,
                    RelationshipType::Unknown(text) if **text == *TEXTURE_TYPE)
        };
        own.relationships.retain(|r| !is_texture(r));
        let mut others = self.package.relationships.values();
        let is_needed =
            is_used_elsewhere || others.any(|r| r.relationships.iter().any(|r| r.target == *path));
        let bytes = match is_needed {
            true => None,
            false => self.package.unknown_parts.remove_entry(path),
        };
        self.undo.push(Box::new(move |package| {
            package.unknown_parts.extend(bytes);
            package.relationships.insert(file, old);
        }));
        Ok(())
    }

    /// Returns the path of the file with the relationships of a model part.
    fn relationships_file(&self, part: &Option<PathResource>) -> Result<PathResource, Error> {
        let file = |part: &PathResource| {
            let (folder, name) = part.as_str().rsplit_once('/')?;
            PathResource::try_from(format!("{folder}/_rels/{name}.rels")).ok()
        };
        if let Some(part) = part {
            return file(part).map_or_else(|| problem("its model file has no valid path"), Ok);
        }
        let files = self.package.relationships.iter();
        let mut root = files
            .filter(|(file, _)| file.as_str() == "/_rels/.rels")
            .flat_map(|(_, relationships)| &relationships.relationships)
            .filter(|relationship| relationship.relationship_type == RelationshipType::Model);
        let path = root
            .next()
            .and_then(|relationship| file(&relationship.target));
        path.map_or_else(|| problem("the file does not name its main model"), Ok)
    }

    fn taken_paths(&self) -> HashSet<String> {
        let package = &self.package;
        let paths = package
            .unknown_parts
            .keys()
            .chain(package.unknown_unrelated_parts.keys())
            .chain(package.thumbnails.keys())
            .chain(package.toolpath_layers.keys())
            .chain(package.sub_models.keys());
        let relationships = package.relationships.values();
        let targets = relationships.flat_map(|r| &r.relationships);
        paths
            .chain(targets.map(|relationship| &relationship.target))
            .map(|path| path.as_str().to_ascii_lowercase())
            .collect()
    }
}

/// Returns the name of an image file without its extension, and without characters that are not allowed in a path.
pub(crate) fn simple_name(name: &str) -> String {
    let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
    let is_simple = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let name = name.chars().map(|c| if is_simple(c) { c } else { '_' });
    let name: String = name.take(100).collect();
    if name.is_empty() {
        "image".into()
    } else {
        name
    }
}

/// Returns the extension for the bytes of a PNG or JPEG file, or `None` for something else.
pub(crate) fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        _ => None,
    }
}

pub(crate) fn content_type(path: &PathResource) -> TextureContentType {
    match path.as_str().to_ascii_lowercase().ends_with(".png") {
        true => TextureContentType::Png,
        false => TextureContentType::Jpeg,
    }
}

pub(crate) fn new_texture(id: ResourceId, path: PathResource) -> Texture2D {
    Texture2D {
        id,
        contenttype: content_type(&path),
        path,
        tilestyleu: None,
        tilestylev: None,
        filter: None,
        any_extensions: Default::default(),
    }
}
