use presentator_visual_lab::report::{ProcessMetric, ResourceSample};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

#[derive(Default)]
pub(crate) struct MetricSampler {
    previous: BTreeMap<u32, (f64, Instant)>,
}

impl MetricSampler {
    pub(crate) fn sample(
        &mut self,
        run_dir: &Path,
        checkpoint: &str,
        started: Instant,
    ) -> Result<ResourceSample, String> {
        self.sample_windows(run_dir, checkpoint, started)
    }

    #[cfg(windows)]
    fn sample_windows(
        &mut self,
        run_dir: &Path,
        checkpoint: &str,
        started: Instant,
    ) -> Result<ResourceSample, String> {
        let manifest_path = run_dir.join("manifest.json");
        let text = std::fs::read_to_string(&manifest_path)
            .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
        let manifest: presentator_visual_lab::LabManifest = serde_json::from_str(&text)
            .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
        let processes = process_table();
        let mut selected: BTreeMap<u32, ProcessMetric> = BTreeMap::new();
        selected.insert(
            manifest.lab_pid,
            base_metric("visual-lab-host", manifest.lab_pid, "lab_pid"),
        );
        for participant in &manifest.participants {
            let role = participant.participant_id.clone();
            selected.insert(
                participant.pid,
                base_metric(&role, participant.pid, "participant_pid"),
            );
            for window in &participant.windows {
                if window.kind == "native" && window.owner_pid != participant.pid {
                    selected.insert(
                        window.owner_pid,
                        base_metric(
                            &format!("{role}:powerpoint"),
                            window.owner_pid,
                            "native_window_owner_pid",
                        ),
                    );
                }
            }
        }
        let roots: Vec<u32> = selected.keys().copied().collect();
        for (pid, parent) in &processes {
            if selected.contains_key(pid) {
                continue;
            }
            let Some(mut ancestor) = *parent else {
                continue;
            };
            let mut depth = 0;
            while ancestor != 0 && depth < 16 {
                if let Some(root) = roots.iter().find(|root| **root == ancestor) {
                    let role = selected
                        .get(root)
                        .map(|metric| metric.role.clone())
                        .unwrap_or_else(|| "unknown".into());
                    selected.insert(
                        *pid,
                        base_metric(
                            &format!("{role}:child"),
                            *pid,
                            &format!("descendant_of={root}"),
                        ),
                    );
                    break;
                }
                let Some(next) = processes
                    .iter()
                    .find(|(pid, _)| *pid == ancestor)
                    .and_then(|(_, parent)| *parent)
                else {
                    break;
                };
                ancestor = next;
                depth += 1;
            }
        }
        let now = Instant::now();
        for metric in selected.values_mut() {
            fill_process_metric(metric, &processes, self.previous.get(&metric.pid));
            if let Some(total) = metric.cpu_seconds_total {
                self.previous.insert(metric.pid, (total, now));
            } else {
                self.previous.remove(&metric.pid);
            }
        }
        self.previous.retain(|pid, _| selected.contains_key(pid));
        Ok(ResourceSample {
            checkpoint: checkpoint.into(),
            timestamp_ms: presentator_visual_lab::report::now_ms(),
            monotonic_elapsed_ms: started.elapsed().as_millis() as u64,
            processes: selected.into_values().collect(),
            lifecycles: manifest
                .participants
                .iter()
                .filter_map(|participant| {
                    participant
                        .lifecycle
                        .clone()
                        .map(|lifecycle| (participant.participant_id.clone(), lifecycle))
                })
                .collect(),
            preview: super::preview_host::resource_diagnostics(),
        })
    }

    #[cfg(not(windows))]
    fn sample_windows(
        &mut self,
        _run_dir: &Path,
        _checkpoint: &str,
        _started: Instant,
    ) -> Result<ResourceSample, String> {
        Err("process metrics доступны только в Windows".into())
    }
}

fn base_metric(role: &str, pid: u32, attribution: &str) -> ProcessMetric {
    ProcessMetric {
        role: role.into(),
        pid,
        attribution: attribution.into(),
        ..Default::default()
    }
}

#[cfg(windows)]
fn process_table() -> Vec<(u32, Option<u32>)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return Vec::new();
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut result = Vec::new();
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                result.push((entry.th32ProcessID, Some(entry.th32ParentProcessID)));
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        result
    }
}

#[cfg(windows)]
fn fill_process_metric(
    metric: &mut ProcessMetric,
    processes: &[(u32, Option<u32>)],
    previous: Option<&(f64, Instant)>,
) {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::{
        GetGuiResources, GetProcessHandleCount, GetProcessTimes, OpenProcess,
        QueryFullProcessImageNameW, GR_GDIOBJECTS, GR_USEROBJECTS,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    metric.parent_pid = processes
        .iter()
        .find(|(pid, _)| *pid == metric.pid)
        .and_then(|(_, parent)| *parent);
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, metric.pid) else {
            metric.attribution.push_str("; process_unavailable");
            return;
        };
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user).is_ok() {
            let ticks = |value: FILETIME| {
                ((value.dwHighDateTime as u64) << 32) | value.dwLowDateTime as u64
            };
            metric.creation_time_ms = Some(
                ticks(creation)
                    .saturating_sub(116_444_736_000_000_000)
                    / 10_000,
            );
            let total = (ticks(kernel) + ticks(user)) as f64 / 10_000_000.0;
            metric.cpu_seconds_total = Some(total);
            if let Some((previous_total, at)) = previous {
                let elapsed = at.elapsed().as_secs_f64();
                if elapsed > 0.0 && total >= *previous_total {
                    metric.cpu_percent_one_core = Some((total - previous_total) * 100.0 / elapsed);
                }
            }
        }
        let mut memory = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        if GetProcessMemoryInfo(
            process,
            &mut memory as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            memory.cb,
        )
        .is_ok()
        {
            metric.private_memory_bytes = Some(memory.PrivateUsage as u64);
            metric.working_set_bytes = Some(memory.WorkingSetSize as u64);
        }
        let mut handles = 0;
        if GetProcessHandleCount(process, &mut handles).is_ok() {
            metric.handle_count = Some(handles);
        }
        metric.gdi_object_count = Some(GetGuiResources(process, GR_GDIOBJECTS));
        metric.user_object_count = Some(GetGuiResources(process, GR_USEROBJECTS));
        let mut image_name = [0u16; 260];
        let mut image_len = image_name.len() as u32;
        if QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(image_name.as_mut_ptr()),
            &mut image_len,
        )
        .is_ok()
        {
            let path = String::from_utf16_lossy(&image_name[..image_len as usize]);
            metric.process_name = Path::new(&path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
        }
        let _ = CloseHandle(process);
    }
    metric.hwnd_count = Some(presentator_visual_lab::window::enumerate_pid_windows(metric.pid).len());
    metric.thread_count = processes
        .iter()
        .find(|(pid, _)| *pid == metric.pid)
        .and_then(|_| thread_count(metric.pid));
    classify_shared_webview(metric);
}

fn classify_shared_webview(metric: &mut ProcessMetric) {
    if metric.role.ends_with(":child")
        && metric.process_name.as_deref() == Some("msedgewebview2.exe")
    {
        metric.role = "shared:webview2".into();
        metric.attribution.push_str("; not_uniquely_attributable_to_one_participant");
    }
}

#[cfg(windows)]
fn thread_count(pid: u32) -> Option<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, THREADENTRY32, TH32CS_SNAPTHREAD,
    };
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).ok()?;
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut count = 0;
        if Thread32First(snapshot, &mut entry).is_ok() {
            loop {
                if entry.th32OwnerProcessID == pid {
                    count += 1;
                }
                if Thread32Next(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        Some(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_descendants_are_not_charged_to_controller_or_one_agent() {
        let mut metric = base_metric("controller:child", 10, "descendant_of=1");
        metric.process_name = Some("msedgewebview2.exe".into());
        classify_shared_webview(&mut metric);
        assert_eq!(metric.role, "shared:webview2");
        assert!(metric.attribution.contains("not_uniquely_attributable"));

        let mut rust = base_metric("agent-01:child", 11, "descendant_of=2");
        rust.process_name = Some("presentator.exe".into());
        classify_shared_webview(&mut rust);
        assert_eq!(rust.role, "agent-01:child");
    }
}
