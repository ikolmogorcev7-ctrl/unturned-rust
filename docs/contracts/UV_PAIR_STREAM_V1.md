# UV_PAIR_STREAM_V1

An optional standalone UV0 stream accompanies one validated position cache. It holds no positions, textures, material choice, source paths or executable content. This contract does not alter UPOSCHR1. Producers use authored data and a checked `CharacterUvView`. Consumers receive a validated position cache and an independently supplied expected position generation. An editor can change UVs without rewriting positions.

## Bytes

Integers and f32 bit patterns use little endian. There is no alignment padding.

| Field | Bytes | Rule |
| --- | ---: | --- |
| Magic and version | 8 | ASCII `UVPAIR01` |
| Position generation | 32 | Raw bytes equal to both the expected key and the supplied cache generation |
| Mesh count | 4 | u32, 1 or 2, equal to the cache |
| Record for each mesh | 8 + 8 × N | u32 ordinal starting at 0, u32 vertex count N, then N ordered pairs of f32 U and V |
| SHA-256 | 32 | Raw digest of all preceding bytes starting at the magic |

Each count must equal the corresponding admitted position count. At most 50,000 vertices per mesh and 100,000 in total give a maximum of 800,092 bytes including both record headers and the digest. Every component must be finite. Signed zero, finite coordinates outside the unit interval, seams and order are preserved. No transformation, wrapping, welding, sorting or V inversion is permitted. An extra byte or a truncated record is an error.

## Admission

Check the input size cap before hashing. Bound totals and offsets with checked arithmetic. Validate the entire input, counts, generation, digest and finite components before allocating output arrays. One linear preflight plus decoding is sufficient. Reserve fallibly, consume only the input slice and expose immutable per-ordinal pairs with checked access. Reuse the validated cache identities, with no copies of position payloads or strings. Never derive the expected generation solely from an untrusted header. Failed encoding or decoding produces no published partial result.

The digest detects damage. A writer can forge a new digest, change UVs or reorder equal-sized values. The format does not authenticate the producer, prove the original vertex order or select a material. Provenance, trusted pairing, file publication and renderer integration belong to the caller. No I/O or runtime selection is required by this contract.
