//! Hora local `hh:mm` de um instante (`_hhmm` de `agent_file_marks.dart`, sobre `DateTime` local).
//!
//! A biblioteca padrão não conhece fuso. No Unix o deslocamento vem de `localtime_r`; onde
//! não há (Windows) cai em UTC, sem erro.

/// `hh:mm` na hora local de `epoch_ms`.
pub fn hhmm(epoch_ms: u64) -> String {
    let secs = i64::try_from(epoch_ms / 1000).unwrap_or(i64::MAX);
    hhmm_with_offset(secs, local_offset_secs(secs))
}

/// `hh:mm:ss` na hora local de `epoch_ms`.
pub fn hhmmss(epoch_ms: u64) -> String {
    let secs = i64::try_from(epoch_ms / 1000).unwrap_or(i64::MAX);
    let offset = local_offset_secs(secs);
    let day_secs = secs.saturating_add(offset).rem_euclid(86_400);
    format!(
        "{:02}:{:02}:{:02}",
        day_secs / 3600,
        day_secs % 3600 / 60,
        day_secs % 60
    )
}

/// `hh:mm` de `epoch_secs` deslocado de `offset_secs` em relação a UTC.
fn hhmm_with_offset(epoch_secs: i64, offset_secs: i64) -> String {
    let day_secs = epoch_secs.saturating_add(offset_secs).rem_euclid(86_400);
    format!("{:02}:{:02}", day_secs / 3600, day_secs % 3600 / 60)
}

/// Data e hora local de um instante (`DateTime.toLocal()` do Dart), com o fuso de `hhmm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

/// `epoch_ms` na hora local.
pub fn local_time(epoch_ms: u64) -> LocalTime {
    let secs = i64::try_from(epoch_ms / 1000).unwrap_or(i64::MAX);
    local_time_with_offset(secs, local_offset_secs(secs))
}

/// Formata a data local como `YYYY-MM-DD`.
pub fn format_local_date(epoch_ms: u64) -> String {
    let lt = local_time(epoch_ms);
    format!("{:04}-{:02}-{:02}", lt.year, lt.month, lt.day)
}

/// Formata data e hora local compactas (`DD/MM HH:MM`).
pub fn format_short_date_time(epoch_ms: u64) -> String {
    let lt = local_time(epoch_ms);
    format!(
        "{:02}/{:02} {:02}:{:02}",
        lt.day, lt.month, lt.hour, lt.minute
    )
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: u32) -> Option<u32> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if is_leap_year(year) { 29 } else { 28 }),
        _ => None,
    }
}

/// Inverso de `civil_from_days` (Howard Hinnant): dias desde 1970-01-01.
pub fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    let max_day = days_in_month(year, month)?;
    if day == 0 || day > max_day {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn local_datetime_with_offset(
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    offset_secs: i64,
) -> Option<u64> {
    if hour > 23 || minute > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day)?;
    let local_secs = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3600 + i64::from(minute) * 60)?;
    let utc_secs = local_secs.checked_sub(offset_secs)?;
    let utc_secs_u64 = u64::try_from(utc_secs).ok()?;
    utc_secs_u64.checked_mul(1_000)
}

/// Converte uma data/hora no fuso local para epoch UTC em milissegundos.
pub fn local_datetime_to_epoch_ms(
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
) -> Option<u64> {
    let approx_utc = local_datetime_with_offset(year, month, day, hour, minute, 0)?;
    let approx_secs = i64::try_from(approx_utc / 1_000).ok()?;
    let offset = local_offset_secs(approx_secs);
    let refined_ms = local_datetime_with_offset(year, month, day, hour, minute, offset)?;
    let refined_secs = i64::try_from(refined_ms / 1_000).ok()?;
    let refined_offset = local_offset_secs(refined_secs);
    if refined_offset != offset {
        local_datetime_with_offset(year, month, day, hour, minute, refined_offset)
    } else {
        Some(refined_ms)
    }
}

/// Interpreta data (`YYYY-MM-DD`, `DD/MM/YYYY`, `DD/MM` ou vazio = hoje) e hora (`HH:MM`)
/// no fuso local.
pub fn parse_local_date_time(date_str: &str, time_str: &str, fallback_now_ms: u64) -> Option<u64> {
    let (h_str, m_str) = time_str.trim().split_once(':')?;
    let hour: u32 = h_str.trim().parse().ok()?;
    let minute: u32 = m_str.trim().parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    let fallback = local_time(fallback_now_ms);
    let trimmed_date = date_str.trim();
    let (year, month, day) = if trimmed_date.is_empty() {
        (fallback.year, fallback.month, fallback.day)
    } else if let Some((a, rest)) = trimmed_date.split_once('-') {
        let (b, c) = rest.split_once('-')?;
        (
            a.trim().parse::<i64>().ok()?,
            b.trim().parse::<u32>().ok()?,
            c.trim().parse::<u32>().ok()?,
        )
    } else if let Some((a, rest)) = trimmed_date.split_once('/') {
        if let Some((b, c)) = rest.split_once('/') {
            (
                c.trim().parse::<i64>().ok()?,
                b.trim().parse::<u32>().ok()?,
                a.trim().parse::<u32>().ok()?,
            )
        } else {
            (
                fallback.year,
                rest.trim().parse::<u32>().ok()?,
                a.trim().parse::<u32>().ok()?,
            )
        }
    } else {
        return None;
    };
    local_datetime_to_epoch_ms(year, month, day, hour, minute)
}

fn local_time_with_offset(epoch_secs: i64, offset_secs: i64) -> LocalTime {
    let t = epoch_secs.saturating_add(offset_secs);
    let days = t.div_euclid(86_400);
    let day_secs = t.rem_euclid(86_400);
    // `civil_from_days` de Howard Hinnant.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    LocalTime {
        year,
        month: u32::try_from(month).unwrap_or(1),
        day: u32::try_from(day).unwrap_or(1),
        hour: u32::try_from(day_secs / 3600).unwrap_or(0),
        minute: u32::try_from(day_secs % 3600 / 60).unwrap_or(0),
    }
}

// `time_t` e `tm_gmtoff` já são i64 em alvos de 64 bits, mas não nos de 32.
#[cfg(unix)]
#[allow(clippy::useless_conversion)]
fn local_offset_secs(epoch_secs: i64) -> i64 {
    let t = libc::time_t::try_from(epoch_secs).unwrap_or_default();
    // SAFETY: `tm` é um struct C de inteiros (e um ponteiro), válido zerado; `localtime_r`
    // só lê `t` e escreve em `tm`, ambos vivos e exclusivos nesta chamada, e é a variante
    // reentrante (não usa o buffer estático de `localtime`).
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let filled = unsafe { libc::localtime_r(&t, &mut tm) };
    if filled.is_null() {
        0
    } else {
        i64::from(tm.tm_gmtoff)
    }
}

#[cfg(not(unix))]
fn local_offset_secs(_epoch_secs: i64) -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formata_com_zero_a_esquerda_e_aplica_o_fuso() {
        // 2026-01-01 03:05:00 UTC
        let t = 1_767_236_700;
        assert_eq!(hhmm_with_offset(t, 0), "03:05");
        assert_eq!(hhmm_with_offset(t, -3 * 3600), "00:05");
        assert_eq!(hhmm_with_offset(t, -4 * 3600), "23:05");
        assert_eq!(hhmm_with_offset(t, 5 * 3600 + 30 * 60), "08:35");
    }

    #[test]
    fn data_local_com_fuso_e_virada_de_dia() {
        // 2026-01-01 03:05:00 UTC
        let t = 1_767_236_700;
        let utc = local_time_with_offset(t, 0);
        assert_eq!(
            (utc.year, utc.month, utc.day, utc.hour, utc.minute),
            (2026, 1, 1, 3, 5)
        );
        // -4h cruza a meia-noite: 2025-12-31 23:05
        let w = local_time_with_offset(t, -4 * 3600);
        assert_eq!(
            (w.year, w.month, w.day, w.hour, w.minute),
            (2025, 12, 31, 23, 5)
        );
        // bissexto: 2024-02-29 12:00 UTC
        let l = local_time_with_offset(1_709_208_000, 0);
        assert_eq!((l.year, l.month, l.day), (2024, 2, 29));
    }

    #[test]
    fn hhmm_local_tem_formato_valido() {
        let s = hhmm(1_767_236_700_000);
        assert_eq!(s.len(), 5);
        assert_eq!(s.get(2..3), Some(":"));
    }

    #[test]
    fn conversao_inversa_data_hora_local_valida_datas() {
        let ms = local_datetime_with_offset(2026, 1, 1, 3, 5, 0).unwrap();
        assert_eq!(ms, 1_767_236_700_000);
        assert_eq!(days_from_civil(2024, 2, 29), Some(19_782));
        assert_eq!(days_from_civil(2025, 2, 29), None);
        assert_eq!(days_from_civil(2026, 4, 31), None);

        let rt = local_datetime_to_epoch_ms(2026, 6, 15, 14, 30).unwrap();
        let lt = local_time(rt);
        assert_eq!(
            (lt.year, lt.month, lt.day, lt.hour, lt.minute),
            (2026, 6, 15, 14, 30)
        );

        let parsed = parse_local_date_time("2026-06-15", "14:30", rt).unwrap();
        assert_eq!(parsed, rt);
        let parsed_br = parse_local_date_time("15/06/2026", "14:30", rt).unwrap();
        assert_eq!(parsed_br, rt);
        assert!(parse_local_date_time("2026-02-30", "10:00", rt).is_none());
        assert!(parse_local_date_time("2026-06-15", "25:00", rt).is_none());
    }
}
