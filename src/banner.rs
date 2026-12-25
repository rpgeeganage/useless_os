pub const ART: &str = "\
 ██╗   ██╗███████╗███████╗██╗     ███████╗███████╗███████╗\n\
 ██║   ██║██╔════╝██╔════╝██║     ██╔════╝██╔════╝██╔════╝\n\
 ██║   ██║███████╗█████╗  ██║     █████╗  ███████╗███████╗\n\
 ██║   ██║╚════██║██╔══╝  ██║     ██╔══╝  ╚════██║╚════██║\n\
 ╚██████╔╝███████║███████╗███████╗███████╗███████║███████║\n\
  ╚═════╝ ╚══════╝╚══════╝╚══════╝╚══════╝╚══════╝╚══════╝\n\
                 owning mind";

pub const FRONTIER_OFF: &str =
    "This device is not connected to a bigger LLM. The local mind is answering.";
pub const FRONTIER_ON: &str =
    "A bigger LLM is configured as an enhancement. The local mind stays in charge.";
pub const REMOTE_ON: &str =
    "Remote mode selected. Check the provider before sending prompts or tool results.";
pub const CORE_ON: &str = "Reasoning is unavailable. Direct actions still work.";

pub fn frontier_notice(ready: bool) -> &'static str {
    if ready {
        FRONTIER_ON
    } else {
        FRONTIER_OFF
    }
}

pub fn mode_notice(mode: &str, frontier_ready: bool) -> &'static str {
    match mode {
        "remote" => REMOTE_ON,
        "core" => CORE_ON,
        "stub" => "Stub / Test only. Ordinary prompts are echoed without a model.",
        "local" => frontier_notice(frontier_ready),
        _ => "Inference mode unknown. Check the device status.",
    }
}

pub fn hello(frontier_ready: bool, attached: &[String]) -> String {
    hello_with_capacity(frontier_notice(frontier_ready), attached, "")
}

pub fn hello_with_capacity(notice: &str, attached: &[String], capacity_notice: &str) -> String {
    let mut out = String::from(ART);
    out.push_str("\n\n");
    out.push_str(notice);
    if !capacity_notice.trim().is_empty() && capacity_notice.contains("limiting") {
        out.push('\n');
        out.push_str(capacity_notice.trim());
    }
    if !attached.is_empty() {
        out.push_str("\nThere is a connected device: ");
        out.push_str(&attached.join(", "));
        out.push_str(". Do you want me to show them?");
    }
    out.push_str("\nTell me what you want. quit exits.");
    out
}
