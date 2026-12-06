# Changelog

## Unreleased

### Added

- New `Table` declaration macro with `#[derive(Table)]` proc_macro.  
  `Table` should be derived on an "item" struct: each field of type `T` will correspond to a table row of 
  `Vec<T>`, with the same name as the field.  
  Each field may be marked with the `#[borrowed]` attribute to borrow in the generated getters rather than
  copy or clone (for `borrowed` fields, a `<field_name>_owned` getter is generated in addition), in types 
  where cloning may be expensive. By default, without `borrowed`, all types are treated as `Copy`.  
  The old macro, `table_spec!`, has been removed, and has effectively been superseded by the `Table` derive.  
  This is a breaking change.

### Changed

- Refactor crate architecture to use cargo workspaces for `ethel_macros` proc_macro lib crate

### Fixed

- Corrected generation handling of moved index during swap-remove of table's `free()` operation, causing stale indices

## v0.2.0 - 2026/11/13

### Added

- `UploadUniform` implementation for `MeshId` for `uint` GLSL type

- Raycasting & AABB spatial look-up functions for `SpatialHash` types

- Pause/start toggle functionality for profiler

- Transient lifetime-bound mapping (non persistent/coherent) for `PartitionedBuffer`s abstractions

### Changed

- Update partitioned buffer abstractions to use named buffers according to DSA

### Fixed

- Correct `Column` indices de-sync over `free()` calls

## v0.1.0 - 2026/10/30

Base pre-changelog state
