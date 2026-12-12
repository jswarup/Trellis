# Drove: Rust-GPU SPIR-V Shaders & Host Program Contracts

## Why is there another Cargo package here?

The desktop program runs on the host processor. A shader is a small program built for a graphics processor. Even when both are written in Rust, each needs output its own target can understand. This explains why a Trellis build can spend time compiling shaders before you have opened a window.

Follow `double_cs` as a small example. Its job is to double a number at an output position. The shader build produces SPIR-V, an instruction format for shader programs. The host side needs the compiled program and its entry point, the name used to select which function should run. The two directories below show those two sides.

### Follow the doubling shader from source to build output

As a hand calculation, imagine storage that starts with `[3, 5]`. Work at position zero reads 3 and writes 6. Work at position one reads 5 and writes 10. The positions tell separate invocations, or individual executions of the shader, which value to update.

During a root build, the build script compiles the shader crate and makes the resulting program available to the host. The host-side contract records such details as the name of the entry point and where its storage buffer is bound. You can read the shader and then find that matching name on the host side. Building the artifact is the step that makes it available to a backend. Dispatch and result readback belong to the compute path. [Build script](../../tools/build.rs) · [Host contracts](../../src/salvus/drove/) · [Shader implementation](../../src/salvus/drove/src/) · [Swarm compute guide](swarm.md)

**Path:** [`src/salvus/drove/`](../../src/salvus/drove/)\
**Crate Member:** `trellis::drove` (Host Contracts) and nested `drove` (Rust-GPU Workspace Member)  
**Status:** GPU Shader Compilation Framework

---

## 1. Module Overview & Mission

`drove` represents Trellis's GPU shader architecture. It operates across two distinct build environments:
1. **The Nested Rust-GPU Crate (`src/salvus/drove/src/`)**: A separate `no_std` Cargo workspace crate using `spirv-std` that compiles native Rust code into Vulkan-compatible SPIR-V binaries via `rustc_codegen_spirv` in `tools/build.rs`.
2. **The Host Module (`src/salvus/drove/`)**: Compiles as part of `trellis`, exposing typed host entry points (`ComputeEntryPoint`, `GeometryEntryPoint`) and embedding the compiled SPIR-V bytecode directly into the binary.

### Design Principles
- **Rust-to-SPIR-V Native Compilation**: Authoring compute and graphics kernels in idiomatic Rust rather than GLSL or HLSL.
- **Embedded SPIR-V Bytecode**: The compiled `.spv` artifact is embedded at build time (`include_bytes!`), guaranteeing zero external asset dependency at runtime.
- **Strong Entry Point Typing**: Enums and descriptor types prevent mismatched shader stage or binding index errors on the host.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph HostContracts
        HostMod[mod.rs: Drove Host Module]
        ComputeHost[compute.rs: ComputeEntryPoint, ComputeSpirV]
        GeomHost[geometry.rs: GeometryEntryPoint]
        CompHost[composite.rs: CompositeEntryPoint]
    end
    subgraph BuildScript
        BuildRs[tools/build.rs: SpirvBuilder Invocation]
        SpvArtifact[DROVE_SPV_PATH / embedded bytes]
    end
    subgraph NestedShaderCrate
        ShaderLib[src/salvus/drove/src/lib.rs: #![no_std] spirv-std]
        ComputeKernel[src/salvus/drove/src/compute.rs: double_cs]
    end

    BuildRs -->|Compiles| ShaderLib
    ShaderLib --> ComputeKernel
    ComputeKernel --> SpvArtifact
    SpvArtifact -->|Embedded into| ComputeHost
    ComputeHost --> HostMod
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `src/salvus/drove/mod.rs` | Re-exports | Host-side public entry points and descriptors. |
| `src/salvus/drove/compute.rs` | `ComputeEntryPoint`, `ComputeSpirV` | Embeds the compiled SPIR-V bytecode (for `StandardOp::Double`, `None` otherwise) and defines compute entry-point names (`"compute::double_cs"`, etc.). |
| `src/salvus/drove/geometry.rs` | `GeometryEntryPoint`, `GeometryFragmentEntryPoint` | Host descriptors for vertex and fragment mesh rendering pipelines. |
| `src/salvus/drove/composite.rs` | `CompositeEntryPoint` | Host descriptors for post-process composition shaders. |
| `src/salvus/drove/Cargo.toml` | Package manifest | Configures `spirv-std = "0.10.0-alpha.1"` (Rust-GPU git rev `63d5a414`) for `spirv-unknown-vulkan1.1`. |
| `src/salvus/drove/src/lib.rs` | Shader crate entry | `#![no_std]` Rust-GPU crate entry point. |
| `src/salvus/drove/src/compute.rs` | `double_cs` | SPIR-V compute kernel multiplying buffer elements by 2.0. |
| `src/salvus/drove/src/composite.rs`, `geometry.rs` | Placeholder shaders | Stage placeholder doc modules ahead of future WGSL migration. |

---

## 3. Build & Compilation Topology

1. During `cargo build`, Cargo executes `tools/build.rs`.
2. `tools/build.rs` invokes `spirv_builder::SpirvBuilder::new("src/salvus/drove", "spirv-unknown-vulkan1.1")`.
3. The generated SPIR-V file is placed in `target/` and its path is exposed via the environment variable `DROVE_SPV_PATH`.
4. `src/salvus/drove/compute.rs` imports the binary via `include_bytes!(env!("DROVE_SPV_PATH"))`.

---

## 4. Integration Boundaries

- **Upstream Dependencies**: `spirv-std`, `spirv-builder` (in `build.rs`).
- **Downstream Consumers**:
  - `swarm::engine`: Selects `Drove` compute kernels when hardware backends are configured.
  - Future graphics paths: Designed to replace WGSL shaders in `swarm::viewport`.
