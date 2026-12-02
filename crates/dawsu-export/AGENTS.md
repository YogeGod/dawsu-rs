# dawsu-export

- Own output encoding. Preserve encoder profiles, stream serials, sample handling, and bytes used for mix reuse.
- Compare encoders on the same platform. Test file workflows on scratch copies.
- Own Hitsound-only destination checks and file writes. Check all names before creating output, reuse byte-identical files, and publish new files with `dawsu_foundation::safe_write`.
