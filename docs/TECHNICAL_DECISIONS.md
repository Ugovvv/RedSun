# Decisões técnicas

- **D-001 (proposta, não implementada)**: API gráfica via `wgpu` (Vulkan/DX12/GL numa abstração só, Linux+Windows, bem mantida).
  Alternativa: Vulkan direto (`ash`) — mais controle, muito mais custo. Revisar ao iniciar o renderer.
- **D-002**: `gltf` crate usado só para parse do JSON/estrutura, sem validação (`from_slice_without_validation`), porque rejeita
  extensões exigidas como `KHR_mesh_quantization` e `EXT_texture_webp`. Decodificação de accessors é própria (suporta tipos quantizados/normalizados) e
  extensões não suportadas viram warning.
- **D-003**: Cena com componentes tipados e IDs estáveis (UUID) em vez de ECS dinâmico, até existir necessidade real (scripting/plugins). Migração prevista.
- **D-004**: Referências de asset por `AssetId` em `.rsmeta` ao lado do arquivo, caminhos relativos ao projeto.
- **D-005**: Fronteira Rust/C++ adiada: nenhum código C++ até uma biblioteca nativa justificar (ex.: física). Documentar C ABI quando surgir.
- **D-006 (confirmada pelo usuário em 2026-12-06)**: `wgpu` é a API gráfica (Vulkan no Linux, DX12 no Windows).
- **D-007**: Rigging do Red feito no Blender (sem créditos Meshy). Pesos por proximidade, não por calor, por causa da malha desconexa.
