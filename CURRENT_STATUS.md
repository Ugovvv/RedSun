# CURRENT_STATUS (2026-12-06)

> **ATENÇÃO — divergência de repositório.** Esta branch `main` foi criada por engano a partir de um remoto vazio.
> O projeto principal do usuário já existe localmente (`~/Área de trabalho/RedSun`, branch `claude/engine-progress`) com
> renderers software+wgpu, viewer winit, Studio (egui), ADRs e CI, e uma arquitetura própria (`crates/redsun-*`).
> O código deste `main` (`engine/*`) é um esqueleto paralelo e **não deve ser tratado como a engine**. Só o importador GLB
> (`engine/assets`) e o rig do Red são aproveitáveis. Decisão de reconciliação pendente com o usuário.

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

## 3b. Rig do Red (Blender 5.2.4, feito em 2026-12-06)
- Original preservado: `meshy_1796584041783.glb` e `red.blend` intocados. Trabalho numa cena separada `RedRig_Work`.
- Malha: 3996 tris, UVs e textura preservados, sem simplificação. Topologia = "sopa de triângulos" (≈2000 peças soltas, quase todas as arestas abertas): o auto-weight do Blender (calor) não é adequado.
- Esqueleto de 22 ossos, nomes Mixamo-compatíveis sem prefixo (Hips, Spine, Spine1, Spine2, Neck, Head, Left/Right: Shoulder, Arm, ForeArm, Hand, UpLeg, Leg, Foot, ToeBase). Sem dedos (mãos são "luvas" fundidas). Red olha para -Y no Blender; esquerda do personagem = +X.
- Pesos por proximidade a segmentos de osso (função só da posição: vértices coincidentes têm pesos idênticos, sem rasgos), máx. 4 influências, soma 1.0, 0 vértices sem peso.
- 7 clips procedurais (30 fps): Idle (90f), Walk (24f), Run (16f), Jump_Start (12f), Jump_Loop (20f), Falling (24f), Landing (14f). In-place, sem root motion.
- Exportado: `~/Downloads/RedSun_rig/red_rigged.glb` (1,49 MB; 22 joints, 7 animações, texturas WebP re-encodadas pelo exporter do Blender) e `red_rig_work.blend`. O GLB **não está neste repositório** (estava só na máquina do usuário).
- Verificado: pose extrema (braço, joelho, torção, cabeça) sem rasgos; Walk e Run inspecionados em 8 quadros laterais. NÃO inspecionados visualmente: Idle, Jump_*, Falling, Landing. NÃO testado: importação do GLB rigado em outro software/engine.
- Limites: braço erguido >~70° deforma a manga da camiseta; Foot/ToeBase aproximados; sem IK, sem fingers; pose de repouso é braços-baixos (não T-pose) — retargeting de/para T-pose exige correção de offset.
- Não implementados do §14: Turning, Start/Stop Moving, Looking Around, Crouching, Sitting, Interaction.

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
