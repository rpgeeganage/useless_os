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

pub fn frontier_notice(ready: bool) -> &'static str {
    if ready {
        FRONTIER_ON
    } else {
        FRONTIER_OFF
    }
}

pub fn hello(frontier_ready: bool, attached: &[String]) -> String {
    hello_with_capacity(frontier_ready, attached, "")
}

pub fn hello_with_capacity(
    frontier_ready: bool,
    attached: &[String],
    capacity_notice: &str,
) -> String {
    let mut out = String::from(ART);
    out.push_str("\n\n");
    out.push_str(frontier_notice(frontier_ready));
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
