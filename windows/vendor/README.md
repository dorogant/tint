# Vendored crates

## wgpu-hal 30.0.2

The crate as published on crates.io, with one change in `src/dx12/command.rs`:
the Direct3D 12 command encoder gives back the memory of its intermediate copy
buffers (`free_intermediate_copy_bufs`, called from `reset_all` and `Drop`).

Direct3D 12 copies a buffer into a texture only from an offset that is a
multiple of 512. For any other offset wgpu-hal copies through a buffer of its
own, and when the encoder was reset it dropped those buffers without
`free_resource`: the D3D12 resource went, but its place in gpu-allocator's
heaps stayed taken for the device's whole life. femtovg stages image uploads at
256-byte offsets, so every other cover, thumbnail and glyph page Tint uploads
left at least 64 KB behind.

Measured in Tint on an Intel UHD 620, opening each playlist twice and scrolling
Albums: 942 such buffers (58.9 MB) and 128 MB reserved before, none and 88 MB
reserved after; private bytes after the same walk 540 MB before, 474 MB after.

To update: take the next wgpu-hal release from crates.io and check whether
`reset_all` in `src/dx12/command.rs` still drops `intermediate_copy_bufs`
without freeing them. If it frees them, delete this folder and the
`[patch.crates-io]` entry in `../Cargo.toml`.
