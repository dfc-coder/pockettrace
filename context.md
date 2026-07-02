# Maturity audit — PocketTrace

## Resumen ejecutivo

PocketTrace ya parece un **producto utilizable / early product**, no solo demo: tiene contrato de snapshot, CLI, servidor local, UI, export Markdown, límites de seguridad y tests que cubren el flujo principal.

## Evidencia de naming

- Nombre actual consistente: **PocketTrace** en README, Cargo.toml, CHANGELOG y docs.
- No encontré evidencia de “complancient” en el repo.
- Sí hay restos temáticos históricos de “inspector” en el roadmap/changes (`local-langsmith-trace-inspector-core`, `inspector-polish-maintenance`), pero no como nombre activo del proyecto.

## Fortalezas por dimensión

- **Value prop 1 frase**: clara y explícita en README (“local-first trace inspector for debugging application runs”).
- **Uso real**: loop completo `ingest -> serve -> list/search/export`, más HTTP ingest y shutdown.
- **Scope / limits**: muy bien acotados; local-only, sin auth/multi-user/Otel/telemetry cloud.
- **Contratos de entrada/salida**: snapshot schema v1, campos requeridos/opcionales, límites, CLI contract y API routes documentados.
- **Quickstart 5 min**: simple y reproducible con `cargo run -- ingest` + `serve` + `list/search/export`.
- **Arquitectura del flujo core**: `cli -> http/server -> router -> storage/sqlite -> domain validation`, con export separado.
- **Interfaces**: CLI + HTTP API + UI HTML/SSE; bien enumeradas.
- **Inspectabilidad/diagnóstico**: troubleshooting, errores cortos, docs de contratos, export Markdown útil para compartir.
- **Seguridad/privacidad**: host/origin allowlist, límites de body/headers/path, errores genéricos, CSP, redacción conservadora en export.
- **Pruebas que protegen comportamiento**: hay tests de validación, tree rendering, import idempotente, HTTP ingest, roundtrip storage/UI.
- **Mantenibilidad**: módulos chicos y separados (`domain`, `storage`, `http`, `export`, `cli`), con schema/config centralizados.

## Gaps / riesgos

- **Release/versioning**: hay versión `0.2.0`, pero no vi release process formal, changelog aún “Unreleased” y sin evidencia de tags/build artifact policy.
- **Observability/support**: logging existe mínimo; no vi métricas, health endpoint o soporte operativo más allá de troubleshooting.
- **Polish UX/DX**: el CLI es funcional pero básico; no vi autocompletado, help rico, ni ejemplos de errores muy guiados.
- **Examples**: buenos ejemplos JSON, pero faltan escenarios más variados / “real world” documentados como recetas.
- **Product stage**: todavía no llega a “final mature”; le falta blindaje operativo y disciplina de release para parecer solución madura.

## Estado de producto

- **Stage estimado**: **MVP+ / early product**.
- Ya resuelve el flujo principal con límites y contratos definidos.
- Aún no parece “final mature” por falta de release discipline, observability y soporte operativo más formal.

## Top 5 próximos pasos

1. Formalizar release/versioning (tagging, release checklist, changelog policy).
2. Agregar observabilidad mínima (logs estructurados o trazas internas, y quizá health/readiness local).
3. Expandir ejemplos con casos reales de uso y errores comunes.
4. Endurecer aún más los tests de regresión sobre contratos/seguridad del HTTP boundary.
5. Mejorar DX del CLI (`help`, ejemplos, mensajes de error y discoverability).
