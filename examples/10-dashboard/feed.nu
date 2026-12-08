# Sends readings to the dashboard (example 10): three presses, one reading each per second, as a
# gateway would POST them. press-03 starts to overheat and shake after 30 seconds.
#
#   nu examples/10-dashboard/feed.nu [--url http://127.0.0.1:3003] [--seconds 90]

def main [--url: string = "http://127.0.0.1:3003", --seconds: int = 90] {
    let machines = ["press-01" "press-02" "press-03"]
    let start = (date now | format date "%s" | into int)
    for i in 0..<$seconds {
        let ts = $start + $i
        let rows = ($machines | enumerate | each { |m|
            let wobble = ((($ts * 7919) + ($m.index * 104729)) mod 100) / 100.0
            let drift = if $m.item == "press-03" and $i >= 30 { ($i - 30) * 0.2 } else { 0.0 }
            {
                machine: $m.item
                ts: $ts
                temp: (64.0 + $wobble * 3.0 + $drift * 3.0 | math round --precision 1)
                vib: (1.1 + $wobble * 0.4 + $drift * 0.2 | math round --precision 2)
            }
        })
        http post --content-type application/json $"($url)/readings" ($rows | to json --raw) | ignore
        print -n $"\r($i + 1)/($seconds) s"
        sleep 1sec
    }
    print ""
}
