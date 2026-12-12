//! HTML support shared by the EPUB and HTML formats: named entities and the conversion of
//! real-world HTML into something an XML parser accepts.

mod entities;
mod entity_table;
mod normalizer;

pub use entities::lookup_entity;
pub use normalizer::Html5Normalizer;
