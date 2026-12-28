//! Liest 3MF: ein ZIP-Archiv mit Teilen, ihrer Lage und bei Slicern auch ihren Aufgaben.

mod model;
mod roles;
mod xml;
mod zip;

use crate::mend::{Mends, mend};
use crate::paint::{Coat, Field, Mark};
use crate::stl::{LoadError, clean};
use crate::{Join, Part, Triangle};
use model::{Model, Move, read_model};
use roles::{Role, Roles, read_roles};
use std::collections::{HashMap, hash_map::Entry};
use std::sync::Arc;
use xml::tags;
use zip::Zip;

/// Der Inhalt einer 3MF-Datei.
#[derive(Debug)]
pub struct Loaded {
    pub parts: Vec<Part>,
    /// Bemalung aus einem anderen Slicer, die nicht übernommen ist.
    pub paint_lost: bool,
    /// Ebenso Körper, die nur Einstellungen oder Stützen betreffen.
    pub helpers_lost: bool,
    pub mends: Mends,
}

/// Tiefer verschachtelte Teile gibt es nicht. Ein Kreis würde sonst nie enden.
const DEEP: usize = 16;
/// So viele Kopien darf eine Datei insgesamt verlangen.
const COPIES: usize = 100_000;

/// Ein Stück eines Teils aus einem Material.
struct Piece {
    role: Role,
    triangles: Vec<Triangle>,
}

/// Liest alle Teile, die auf der Platte liegen sollen. Jedes behält seine Drehung.
pub fn load_3mf(bytes: &[u8]) -> Result<Loaded, LoadError> {
    let zip = Zip::open(bytes).ok_or(LoadError::Broken)?;
    let start = start(&zip).ok_or(LoadError::Broken)?;
    let mut models = HashMap::new();
    models.insert(start.clone(), read_file(&zip, &start)?);
    // Größere Projekte legen jedes Teil in eine eigene Datei
    let more: Vec<String> = models[&start].files().map(str::to_owned).collect();
    for name in more {
        if let Entry::Vacant(e) = models.entry(name) {
            let model = read_file(&zip, e.key())?;
            e.insert(model);
        }
    }
    let roles = read_roles(&zip);
    let main = &models[&start];
    let mut book = Book {
        models: &models,
        roles: &roles,
        copies: 0,
        triangles: 0,
    };
    let mut out = Loaded {
        parts: Vec::new(),
        paint_lost: models.values().any(|m| m.painted),
        helpers_lost: false,
        mends: Mends::default(),
    };
    for item in &main.items {
        let mut pieces = Vec::new();
        let file = item.file.as_ref().unwrap_or(&start);
        let top = (file.as_str(), item.object);
        book.collect(top, item.object, item.place, 0, &mut pieces)?;
        out.helpers_lost |= pieces.iter().any(|p| p.role == Role::Helper);
        let name = roles.name(item.object).map(str::to_owned);
        let name = name.or_else(|| models.get(file)?.objects.get(&item.object)?.name.clone());
        out.parts
            .extend(assemble(name.unwrap_or_default(), pieces, &mut out.mends)?);
    }
    several(&mut out.parts);
    if !out.parts.is_empty() {
        return Ok(out);
    }
    let printed = zip.names().any(|n| n.ends_with(".gcode"));
    Err(if printed {
        LoadError::OnlyPrint
    } else {
        LoadError::Empty
    })
}

/// Der Name der Datei, mit der es losgeht.
fn start(zip: &Zip) -> Option<String> {
    let text = zip.read("_rels/.rels").unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let named = tags(&text)
        .filter(|t| t.opens("Relationship"))
        .find(|t| t.get("Type").is_some_and(|k| k.ends_with("/3dmodel")))
        .and_then(|t| Some(t.get("Target")?.into_owned()));
    named.or_else(|| {
        let mut names = zip.names();
        names.find(|n| n.ends_with(".model")).map(str::to_owned)
    })
}

fn read_file(zip: &Zip, name: &str) -> Result<Model, LoadError> {
    let bytes = zip.read(name).ok_or(LoadError::Broken)?;
    read_model(std::str::from_utf8(&bytes).map_err(|_| LoadError::Broken)?)
}

/// Sucht die Netze zusammen.
struct Book<'a> {
    models: &'a HashMap<String, Model>,
    roles: &'a Roles,
    copies: usize,
    triangles: usize,
}

impl Book<'_> {
    /// Sammelt alles, woraus ein Objekt besteht. `top` ist das Teil auf der Platte.
    fn collect(
        &mut self,
        (file, id): (&str, u32),
        top: u32,
        place: Move,
        depth: usize,
        out: &mut Vec<Piece>,
    ) -> Result<(), LoadError> {
        self.copies += 1;
        if depth > DEEP || self.copies > COPIES {
            return Err(LoadError::Broken);
        }
        let model = self.models.get(file).ok_or(LoadError::Broken)?;
        let object = model.objects.get(&id).ok_or(LoadError::Broken)?;
        for (role, range) in self.roles.of(top, id, object.triangles.len()) {
            self.triangles += range.len();
            if self.triangles > crate::stl::MOST {
                return Err(LoadError::TooLarge);
            }
            let faces = object.triangles[range].iter();
            out.push(Piece {
                role,
                triangles: faces.map(|t| place.face(t)).collect(),
            });
        }
        for c in &object.children {
            let from = c.file.as_deref().unwrap_or(file);
            let place = c.place.then(&place);
            self.collect((from, c.object), top, place, depth + 1, out)?;
        }
        Ok(())
    }
}

/// Setzt ein Teil aus seinen Stücken zusammen. Hat es mehrere Materialien, behält jedes
/// Stück seines.
fn assemble(
    name: String,
    pieces: Vec<Piece>,
    mends: &mut Mends,
) -> Result<Option<Part>, LoadError> {
    let mut mesh = Vec::new();
    let mut colors: Vec<(Option<u8>, usize)> = Vec::new();
    let mut holes = Vec::new();
    for p in pieces {
        let mut own = match clean(p.triangles) {
            Ok(t) => t,
            Err(LoadError::Empty) => continue,
            Err(e) => return Err(e),
        };
        if p.role != Role::Helper {
            *mends = mends.plus(mend(&mut own));
        }
        match p.role {
            Role::Solid(color) => {
                colors.push((color, own.len()));
                mesh.extend(own);
            }
            Role::Hole => holes.push(own),
            Role::Helper => {}
        }
    }
    if mesh.is_empty() {
        return Ok(None);
    }
    let made = |mesh: Vec<Triangle>| {
        let b = crate::Bounds::of(mesh.iter().flatten().copied());
        let mut p = Part::new(name.clone(), mesh);
        p.at = [0, 1].map(|i| (b.min[i] + b.max[i]) / 2.0);
        p.lift = b.min[2];
        p
    };
    let mut part = made(mesh);
    part.color = colors[0].0;
    let mut from = 0;
    for (color, count) in colors {
        if let Some(c) = color.filter(|_| color != part.color) {
            let paint = Arc::make_mut(&mut part.paint[Coat::Color as usize].0);
            for i in from..from + count {
                let mark = Some(Mark::Color(c));
                let whole = Field {
                    at: part.mesh[i],
                    mark,
                };
                paint.insert(i as u32, [whole].into());
            }
        }
        from += count;
    }
    for h in holes {
        // Ein Loch in einem undichten Netz geht nicht. Ohne wäre es ein anderes Teil
        part = part
            .join(&made(h), Join::Less, 0)
            .map_err(|_| LoadError::Broken)?;
    }
    part.lift = 0.0;
    Ok(Some(part))
}

/// Ist alles aus demselben Platz, sagt das nichts: Dann gilt der, den der Nutzer wählt.
fn several(parts: &mut [Part]) {
    let mut all: Vec<Option<u8>> = parts.iter().flat_map(|p| p.colors()).collect();
    all.sort_unstable();
    all.dedup();
    if all.len() == 1 {
        parts.iter_mut().for_each(|p| p.color = None);
    }
}

#[cfg(test)]
mod tests;
