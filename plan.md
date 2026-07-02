# Implementation Plan

## Goal

Llevar PocketTrace de MVP+/producto temprano a un 10/10 medible en Producto, Técnico, Experiencia, Operación y Confianza, sin cambiar su postura local-first ni agregar cloud/auth/telemetría/dependencias pesadas.

## Acceptance Criteria: 10/10 por dimensión

### 1. Producto

- README comunica en menos de 2 minutos: qué es, para quién sirve, límites, no-goals y flujo ingest/list/search/export.
- Hay al menos 3 ejemplos reales y reproducibles: CLI local, HTTP ingest, y dogfood JS sin dependencias pesadas.
- `CHANGELOG.md` tiene una entrada versionada para cada release publicado; `Unreleased` queda reservado para trabajo futuro.
- Roadmap distingue claramente `now / next / later` y cada ítem respeta local-first.
- Criterio de 10/10: un usuario nuevo puede ejecutar quickstart y entender cuándo NO usar PocketTrace sin leer código.

### 2. Técnico

- Contrato de snapshot v1 está cubierto por tests de validación: duplicados, referencias faltantes, parent cross-trace, límites y versión no soportada.
- HTTP boundary tiene regresiones para Host/Origin, content-type, body/path/header limits, errores genéricos y shutdown.
- Export Markdown tiene tests de redacción para claves sensibles anidadas y consistencia docs/código.
- Release checks pasan: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo test --release`.
- Criterio de 10/10: cualquier cambio que rompa contrato, seguridad local o redacción falla en CI/local antes de release.

### 3. Experiencia

- CLI tiene `help`, `--version`, errores cortos con siguiente acción, y smoke tests para éxito y fallo común.
- Quickstart funciona copiando/pegando comandos desde README en una DB temporal.
- Docs de troubleshooting cubren ingest inválido, DB vacía, trace missing, puerto ocupado, export seguro y comandos de validación.
- UI mantiene HTML escapado, assets locales, paginación y búsqueda simple; empty states son claros.
- Criterio de 10/10: un dev puede diagnosticar un problema local común sin abrir issue ni leer source.

### 4. Operación

- Existe checklist de release con versión, changelog, comandos, auditoría de dependencias y evidencia pegable en PR/release.
- CI ejecuta el set mínimo de checks sin servicios externos ni secretos.
- Hay una ruta local de soporte: comandos para recolectar versión, DB path, quick smoke y export seguro manual.
- Logs de servidor siguen locales y no exponen payloads en errores cliente.
- Criterio de 10/10: un maintainer puede cortar release y responder bugs con evidencia reproducible en una sola sesión local.

### 5. Confianza

- `docs/SAFE_SHARING.md`, README y `docs/TROUBLESHOOTING.md` dicen lo mismo sobre redacción: Markdown export redacts conservative sensitive keys; DB/UI/search siguen sin redacción; revisar antes de compartir.
- Threat model local-first está documentado: loopback, no auth, no internet exposure, Host/Origin allowlist, bounded parsing.
- Tests verifican headers de seguridad, errores genéricos y que no haya scripts/assets externos.
- No se agrega telemetry upload, cloud sync, auth, RBAC, framework frontend ni dependencia pesada.
- Criterio de 10/10: las garantías de seguridad/confianza están documentadas, testeadas y no prometen más de lo que el producto hace.

## Tasks

1. **Slice 0 — Baseline de docs y alcance**
   - File: `README.md`
   - Changes: ajustar wording para alinear redacción de export con `docs/SAFE_SHARING.md`; separar Roadmap en `Now / Next / Later`; mantener no-goals explícitos.
   - Acceptance: `grep -n "redact\|unredacted\|Roadmap\|What it is not" README.md docs/*.md` muestra mensajes consistentes.

2. **Slice 1 — Disciplina de release mínima**
   - File: `CHANGELOG.md`
   - Changes: mover el contenido actual de `Unreleased` a `0.2.0 - YYYY-MM-DD`; dejar `Unreleased` vacío o con plantilla.
   - File: `README.md`
   - Changes: convertir `Release checks` en una checklist pegable para PR/release.
   - New File: `docs/RELEASE.md`
   - Changes: checklist corta: bump version en `Cargo.toml`, changelog, comandos, `cargo audit` o evidencia equivalente, smoke quickstart.
   - Acceptance: release checklist menciona todos los comandos de validación y no introduce tooling nuevo obligatorio salvo `cargo audit` ya documentado.

3. **Slice 2 — CI local-first y sin servicios extra**
   - New File: `.github/workflows/ci.yml`
   - Changes: workflow Rust estable con `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`; evitar cache/setup complejo salvo acciones estándar.
   - File: `README.md`
   - Changes: enlazar CI esperado con los mismos comandos locales.
   - Acceptance: workflow usa solo cargo y no requiere secrets, cloud services, DB service ni nuevas dependencias.

4. **Slice 3 — Tests de contrato y seguridad HTTP**
   - File: `src/lib.rs`
   - Changes: agregar/regupar tests unitarios existentes para contrato snapshot v1 y límites faltantes si no están cubiertos; no crear framework de fixtures grande.
   - File: `src/http/request.rs`
   - Changes: agregar tests unitarios para duplicate `Content-Length`, transfer-encoding, invalid method/path too long/header too large si faltan.
   - File: `src/http/router.rs`
   - Changes: extraer lo mínimo testeable solo si hace falta; agregar tests para Host/Origin/content-type/generic error behavior sin levantar servidor real cuando sea posible.
   - Acceptance: `cargo test validation`, `cargo test request`, `cargo test http` pasan y fallan si se relajan límites o errores genéricos.

5. **Slice 4 — Tests de export y safe sharing**
   - File: `src/export.rs`
   - Changes: agregar tests para redacción case-insensitive, claves parciales (`api_key`, `authorization`, `email`), arrays/objetos anidados y no redacción de claves inocuas.
   - File: `docs/SAFE_SHARING.md`
   - Changes: agregar ejemplo mínimo antes/después de export redacted, dejando claro que no es sanitización completa.
   - File: `docs/TROUBLESHOOTING.md`
   - Changes: corregir contradicción actual: hoy dice “does not sanitize exports automatically”; debe alinearse con redacción conservadora de Markdown export + revisión manual.
   - Acceptance: `cargo test export`; grep de docs no muestra afirmaciones contradictorias sobre redacción.

6. **Slice 5 — CLI/DX polish mínimo**
   - File: `src/cli.rs`
   - Changes: agregar `--version`/`version` usando `env!("CARGO_PKG_VERSION")`; mejorar `usage_text()` para incluir ejemplos de next action sin verbose output.
   - File: `tests/cli_smoke.rs`
   - Changes: smoke tests para `--version`, invalid command non-zero, missing export id non-zero, ingest invalid JSON non-zero con referencia a docs.
   - File: `README.md`
   - Changes: documentar `pockettrace --version` y un ejemplo de error común.
   - Acceptance: `cargo test --test cli_smoke` cubre éxito y fallos comunes sin fixtures pesadas.

7. **Slice 6 — Observabilidad/support local, sin telemetría**
   - File: `docs/TROUBLESHOOTING.md`
   - Changes: agregar sección “Support bundle manual”: versión, comando ejecutado, OS/Rust version si aplica, DB path, input redacted sample, output de `cargo run -- help`; no automatizar ZIP ni upload.
   - File: `README.md`
   - Changes: agregar nota de logs locales: errores cliente genéricos, detalles solo stderr local.
   - Optional File: `src/cli.rs`
   - Changes: considerar `doctor` solo si el usuario lo pide después; por defecto no agregar comando nuevo.
   - Acceptance: docs explican cómo reportar bug reproducible sin subir DB ni payload completo.

8. **Slice 7 — Ejemplos reales reproducibles**
   - File: `examples/traces.json`
   - Changes: mantener ejemplo básico estable; no inflarlo.
   - File: `examples/multi_run.json`
   - Changes: verificar que representa múltiples apps/runs y referenciarlo desde README.
   - New File: `examples/javascript/README.md`
   - Changes: documentar cómo emitir snapshot JSON desde JS con `fetch`/`curl`; sin npm package todavía.
   - New File: `examples/javascript/emit_snapshot.mjs`
   - Changes: script pequeño sin dependencias que imprime o POSTea snapshot v1 local.
   - Acceptance: `node examples/javascript/emit_snapshot.mjs > /tmp/pockettrace-js.json && cargo run -- --db-path /tmp/pockettrace-js.db ingest /tmp/pockettrace-js.json` funciona si Node está instalado; si no, README mantiene alternativa curl.

9. **Slice 8 — Experiencia UI/docs consistency pass**
   - File: `src/http/ui.rs`
   - Changes: revisar empty states, labels y escaped rendering tests existentes; agregar test mínimo si falta un caso claro.
   - File: `docs/CONTRACTS.md`
   - Changes: asegurar que CLI/HTTP contract coincida con README y código (`--version` si se agregó).
   - File: `README.md`
   - Changes: actualizar route/CLI tables si cambió algo.
   - Acceptance: `cargo test ui`; `grep -R "pockettrace \[--db-path" README.md docs/CONTRACTS.md` muestra contratos sincronizados.

10. **Slice 9 — Gate final de madurez 10/10**
    - New File: `docs/MATURITY.md`
    - Changes: matriz corta con las cinco dimensiones, criterios medibles, evidencia/link a tests/docs/comandos, y fecha de revisión.
    - File: `README.md`
    - Changes: enlazar `docs/MATURITY.md` solo si no hace ruido al quickstart.
    - Acceptance: cada dimensión apunta a evidencia concreta; no hay promesas cloud/auth/telemetry.

## Files to Modify

- `README.md` - alinear posicionamiento, release checks, CLI docs, examples, support notes, maturity link.
- `CHANGELOG.md` - establecer release discipline versionada.
- `docs/CONTRACTS.md` - mantener contrato CLI/HTTP sincronizado con código.
- `docs/TROUBLESHOOTING.md` - corregir redacción/export, agregar support manual.
- `docs/SAFE_SHARING.md` - ejemplo de redacción y límites de sanitización.
- `src/cli.rs` - `--version` y DX mínimo si se aprueba Slice 5.
- `src/export.rs` - tests de redacción.
- `src/http/request.rs` - tests de parser/límites.
- `src/http/router.rs` - tests de seguridad HTTP si se puede sin servidor real.
- `src/http/ui.rs` - empty states/tests si hay gap real.
- `src/lib.rs` - tests de contrato/validación si los gaps no están ya cubiertos.
- `tests/cli_smoke.rs` - smoke tests CLI éxito/fallo.
- `examples/traces.json` - mantener estable; tocar solo si hay inconsistencia real.
- `examples/multi_run.json` - referenciar/verificar; tocar solo si está roto.
- `Cargo.toml` - solo para version bump futuro; no agregar deps por defecto.

## New Files

- `.github/workflows/ci.yml` - CI mínima Rust/cargo sin secrets ni servicios.
- `docs/RELEASE.md` - checklist de release y evidencia.
- `docs/MATURITY.md` - matriz de 10/10 por dimensión con evidencia.
- `examples/javascript/README.md` - dogfood JS sin package todavía.
- `examples/javascript/emit_snapshot.mjs` - ejemplo JS sin dependencias.

## Dependencies

- Slice 0 debe ir primero: evita que tests/docs consoliden mensajes contradictorios.
- Slice 1 antes de Slice 2: CI debe reflejar la checklist de release.
- Slice 3 y 4 pueden ir en paralelo lógico, pero implementar en PRs separados para review chico.
- Slice 5 depende de actualizar `docs/CONTRACTS.md` en Slice 8 si cambia CLI.
- Slice 7 depende de contrato snapshot estable; no debe preceder a los tests mínimos de Slice 3.
- Slice 9 debe ser último porque referencia evidencia producida por los slices anteriores.

## Review Gates

- Cada slice debe ser un PR/review separado o, como máximo, combinar solo docs-only slices pequeños.
- Gate por slice: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` cuando toca Rust.
- Gate release/final: agregar `cargo test --release` y `cargo audit` o adjuntar justificación si `cargo audit` no está instalado.
- Gate docs consistency: `grep -R "redact\|sanitize\|unredacted" README.md docs/*.md` antes de merge de safe-sharing docs.
- Gate no-scope-creep: rechazar PRs que agreguen cloud, auth, framework frontend, telemetry upload, background sync, RBAC, OpenTelemetry claim o deps nuevas sin decisión explícita.

## Validation Commands

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo test --release
cargo run -- help
cargo run -- --db-path /tmp/pockettrace-plan.db ingest examples/traces.json
cargo run -- --db-path /tmp/pockettrace-plan.db list
cargo run -- --db-path /tmp/pockettrace-plan.db search permission
cargo run -- --db-path /tmp/pockettrace-plan.db export trace_backend_write > /tmp/trace_backend_write.md
cargo audit
```

Optional JS example validation when Node is available:

```bash
node examples/javascript/emit_snapshot.mjs > /tmp/pockettrace-js.json
cargo run -- --db-path /tmp/pockettrace-js.db ingest /tmp/pockettrace-js.json
```

## Out of Scope

- Cloud hosting, sync, telemetry upload, hosted sharing, auth/RBAC, teams/workspaces.
- Frontend framework, dashboards, OpenTelemetry compatibility claim, npm package release.
- New heavy dependencies or abstraction layers for hypothetical future features.
- Automated sanitization guarantees beyond conservative Markdown export redaction.
- Performance rewrites, caching, background workers beyond current bounded local server.

## Risks

- Docs currently conflict on export redaction: `README.md`/`SAFE_SHARING.md` say conservative redaction; `TROUBLESHOOTING.md` says exports are not sanitized automatically. Fix wording before adding trust claims.
- HTTP tests may require small extraction from `handle_connection`; keep extraction minimal and only for testability.
- `cargo audit` may not be installed in contributor environments; release docs should allow equivalent vulnerability evidence, but release should still block without some dependency audit.
- Adding `doctor` is tempting but probably unnecessary now; docs-based support bundle is cheaper and enough until repeated support issues prove otherwise.
- JS example depends on Node for validation; keep curl/static JSON fallback so core project does not depend on Node.

## Structured Acceptance Report

```acceptance-report
{
  "criteriaSatisfied": [
    {
      "id": "criterion-1",
      "status": "satisfied",
      "evidence": "Plan only; scope kept to local-first maturity slices and explicitly excludes cloud/auth/framework/telemetry/heavy deps."
    },
    {
      "id": "criterion-2",
      "status": "satisfied",
      "evidence": "Plan includes measurable criteria, exact files, staged slices, validation commands, review gates, dependencies, and risks."
    }
  ],
  "changedFiles": [
    "/home/dakota/Documents/projects/pockettrace/plan.md"
  ],
  "testsAddedOrUpdated": [],
  "commandsRun": [
    {
      "command": "read README.md docs/CONTRACTS.md docs/TROUBLESHOOTING.md docs/SAFE_SHARING.md CHANGELOG.md Cargo.toml tests/cli_smoke.rs src/cli.rs src/export.rs src/http/server.rs src/domain/validation.rs src/http/router.rs src/http/request.rs",
      "result": "passed",
      "summary": "Inspected current product/docs/test/code evidence needed for a concrete plan."
    },
    {
      "command": "find examples tests docs src/**/*.rs and grep test markers",
      "result": "passed",
      "summary": "Mapped examples, tests, docs, and Rust modules to name exact implementation files."
    }
  ],
  "validationOutput": [
    "No code validation run; planning-only task with no shell execution tool available.",
    "Plan written to /home/dakota/Documents/projects/pockettrace/plan.md."
  ],
  "residualRisks": [
    "Git staged state was not independently verified because only file read/write/search tools were available; no staging commands were run.",
    "Implementation may discover existing lib tests already cover some listed contract gaps; executor should delete redundant planned tests instead of duplicating coverage."
  ],
  "noStagedFiles": true,
  "diffSummary": "Added planning artifact only: staged 10/10 maturity roadmap with acceptance criteria, review gates, validation commands, risks, and out-of-scope constraints.",
  "reviewFindings": [
    "no blockers"
  ],
  "manualNotes": "This is a plan artifact only. No source, docs, examples, tests, or config files were modified besides the requested output file."
}
```
