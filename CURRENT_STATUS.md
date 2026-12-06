# CURRENT_STATUS (2026-12-06)

## 1. O que é
RedSun: engine 2D/3D em Rust (+ C++ onde justificado), editor moderno, runtime independente, MCP dedicado.

## 2. Arquitetura existente
Workspace Cargo: `engine/core` (IDs estáveis, erros), `engine/math` (glam, Transform, Aabb),
`engine/world` (cena, hierarquia, serialização JSON versionada), `engine/assets` (importador GLB, `.rsmeta`),
`tools/redsun-cli` (`inspect`, `preview`).

## 3. O que funciona (testado, `cargo test --workspace`: 10 testes)
- Importador GLB com `KHR_mesh_quantization`, `EXT_texture_webp`, `KHR_texture_transform`, hierarquia de nós.
  Validado no GLB real do Red (11385 vértices, 3996 triângulos, 3 texturas 2048², ~1 unidade de altura).
- Sidecar `.rsmeta` com AssetId estável, caminho relativo, detecção de alteração externa.
- Cena: criar/excluir (subárvore)/reparentar sem ciclos, matriz de mundo, save/load atômico, validação de arquivo corrompido.
- Preview headless por rasterizador CPU (ferramenta de diagnóstico, NÃO é o renderer): `docs/red_import_preview.png`.

## 4. Incompleto / não implementado
Janela, input, renderer GPU, shaders, materiais no engine, editor, runtime, física, animação, áudio, scripting,
MCP, build, C++/FFI, Git UI, biblioteca. Nada disso existe ainda.

## 5. Limitações / problemas conhecidos
- O GLB do Red (`assets/characters/red/red_meshy_v1.glb`, gerado no Meshy) é **mesh estático único**: sem esqueleto,
  sem skin weights, sem animações. Não atende §14 (rig + clips). Precisa de rigging (Blender/Meshy) — Meshy pode gastar créditos: exige autorização.
- A malha tem ~4k triângulos e vem com texturas 2048² "asadas"; as texturas dos mapas (normal/MR) são fracas. Avaliar retopologia/UV limpa.
- Ambiente de desenvolvimento em nuvem não tem GPU/Vulkan: validação visual do renderer exigirá software Vulkan (lavapipe) ou a máquina do usuário.
- Cena usa componentes tipados, não ECS dinâmico (D-003).

## 6. Próximo trabalho útil
1. Decidir API gráfica (proposta: wgpu — ver D-001) e abrir janela (winit) + loop + câmera.
2. Renderizar o Red do importador + chão xadrez procedural.
3. Rigging do Red (precisa de decisão sobre créditos Meshy ou rig manual no Blender).

## 7. Arquivos importantes
`engine/assets/src/gltf_import.rs`, `engine/world/src/lib.rs`, `engine/assets/tests/red_glb.rs`, `docs/TECHNICAL_DECISIONS.md`.
