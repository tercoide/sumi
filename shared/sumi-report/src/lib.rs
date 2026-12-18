//! El registro y los informes de error de la suite, como los tienen los programas de Gambas (`AppLog` y `ErrorReport`,
//! de GambasCAD).
//!
//! - [`log`]: un archivo por día en la carpeta `logs` del programa (se conservan los últimos [`log::KEEP_DAYS`]), la
//!   salida de errores, y las últimas líneas en memoria para los informes. Sólo desde el nivel elegido; las
//!   advertencias y errores siempre.
//! - [`report`]: un panic que nadie esperaba se registra con su traza; el programa guarda una copia de recuperación del
//!   diseño abierto y muestra el informe (copiar, guardar, o abrir una incidencia con él). Nada se envía solo: el
//!   usuario ve el informe y decide. Un panic fuera de la guarda del programa ([`report::guard`]) igual deja su informe
//!   en la carpeta `reports`.
//!
//! El programa da su propia carpeta, prefijo de archivo y contexto (el diseño abierto, la herramienta); las ventanas
//! son suyas.

pub mod log;
pub mod report;
