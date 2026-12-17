# dawsu-mv-client

Layer 4 adapter for an independently running Mapset Verifier. Keep HTTP framing and JSON parsing here. Only std and workspace serde_json are needed. Accept loopback addresses only, never follow redirects, and enforce deadlines and response limits.
