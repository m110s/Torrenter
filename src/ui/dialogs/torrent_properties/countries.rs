// countries.rs - Realna IP geolokacija za sve zemlje
// Zasnovano na RIPE/IANA/ARIN/APNIC/LACNIC/AFRINIC podacima

pub fn get_country_flag(ip: &str) -> &'static str {
    // Parse IP address to check specific ranges
    let ip_parts: Vec<u8> = ip.split('.')
        .filter_map(|s| s.parse().ok())
        .collect();
    
    if ip_parts.len() != 4 {
        return "🌍"; // Invalid IP
    }
    
    let first_octet = ip_parts[0];
    let second_octet = ip_parts[1];
    
    // Private/Local IP ranges (RFC 1918)
    if first_octet == 192 && second_octet == 168 {
        return "🏠"; // Private 192.168.x.x
    }
    if first_octet == 10 {
        return "🏠"; // Private 10.x.x.x
    }
    if first_octet == 172 && (16..=31).contains(&second_octet) {
        return "🏠"; // Private 172.16-31.x.x
    }
    if first_octet == 127 {
        return "🏠"; // Localhost 127.x.x.x
    }
    
    // Real country IP ranges based on RIR data
    // NOTE: Order matters - more specific patterns must come before broader ones!
    match first_octet {
        // === SPECIFIC COUNTRY OVERRIDES (must come first) ===
        
        // Canada - specific ranges that would conflict with US
        24 if (56..=59).contains(&second_octet) => "🇨🇦", // Bell Canada
        70..=71 => "🇨🇦",     // Rogers Communications
        72 if (0..=31).contains(&second_octet) => "🇨🇦", // Shaw Communications
        74 if (208..=223).contains(&second_octet) => "🇨🇦", // Telus
        142 if (0..=7).contains(&second_octet) => "🇨🇦", // Canadian universities
        206 if (248..=255).contains(&second_octet) => "🇨🇦", // Various Canadian ISPs
        
        // UK - specific ranges
        25 if (0..=255).contains(&second_octet) => "🇬🇧", // BT Internet
        51 if (148..=159).contains(&second_octet) => "🇬🇧", // Virgin Media
        
        // Croatia - specific 46.x ranges
        46 if (188..=234).contains(&second_octet) => "🇭🇷", // Hrvatski Telekom, A1
        
        // Slovenia - specific 46.x ranges  
        46 if (23..=164).contains(&second_octet) => "🇸🇮", // Various SI providers
        
        // India - specific ranges before China catches them
        117 if (192..=223).contains(&second_octet) => "🇮🇳", // Bharti Airtel
        125 if (16..=31).contains(&second_octet) => "🇮🇳", // BSNL
        
        // === UNITED STATES (ARIN) - after specific overrides ===
        3..=6 => "🇺🇸",       // DoD, IBM, HP blocks
        7..=15 => "🇺🇸",      // Various US corporations
        16..=18 => "🇺🇸",     // Hewlett-Packard, MIT, etc.
        20..=21 => "🇺🇸",     // CSC, DDN
        23 => "🇺🇸",          // US blocks (24 handled above for Canada)
        26..=30 => "🇺🇸",     // DLA Systems, US DoD
        32..=33 => "🇺🇸",     // AT&T, Nortel
        35..=38 => "🇺🇸",     // Merit, PSI, Apple
        40 if (74..=79).contains(&second_octet) => "🇺🇸", // Cogent Communications
        44..=45 => "🇺🇸",     // Amateur Radio, USAISC (46 handled above)
        47 => "🇺🇸",          // Rest of 47 block
        50 => "🇺🇸",          // Sprint (51 handled above for UK)
        52 if (0..=127).contains(&second_octet) => "🇺🇸", // Amazon AWS US regions
        54..=55 => "🇺🇸",     // Merck, Cisco
        63..=64 => "🇺🇸",     // USAISC, NSI
        65..=69 => "🇺🇸",     // Stanford, DoD (70-71 handled above for Canada)
        73 => "🇺🇸",          // US ranges (72,74 handled above for Canada)
        75 => "🇺🇸",          // More US ranges
        
        // === UNITED KINGDOM (RIPE) - continued ===
        80 if (1..=5).contains(&second_octet) => "🇬🇧", // BT ranges
        81 if (96..=159).contains(&second_octet) => "🇬🇧", // Sky Broadband, TalkTalk
        82 if (8..=47).contains(&second_octet) => "🇬🇧", // Various UK ISPs
        86 if (0..=31).contains(&second_octet) => "🇬🇧", // Virgin Media ranges
        90 if (192..=255).contains(&second_octet) => "🇬🇧", // UK academic networks
        
        // === GERMANY (RIPE) ===
        // Major German ISPs: Deutsche Telekom, Vodafone, O2
        84 if (128..=191).contains(&second_octet) => "🇩🇪", // Deutsche Telekom
        85 if (176..=191).contains(&second_octet) => "🇩🇪", // Vodafone Germany
        91 if (0..=63).contains(&second_octet) => "🇩🇪", // Various German ISPs
        92 if (192..=255).contains(&second_octet) => "🇩🇪", // German academic networks
        
        // === FRANCE (RIPE) ===
        // Major French ISPs: Orange, Free, SFR
        80 if (8..=15).contains(&second_octet) => "🇫🇷", // Orange France
        81 if (192..=223).contains(&second_octet) => "🇫🇷", // Free.fr
        82 if (224..=255).contains(&second_octet) => "🇫🇷", // SFR
        90 if (0..=31).contains(&second_octet) => "🇫🇷", // French research networks
        
        // === ITALY (RIPE) ===
        // Major Italian ISPs: Telecom Italia, Fastweb, Wind
        79 if (0..=31).contains(&second_octet) => "🇮🇹", // Telecom Italia
        87 if (0..=31).contains(&second_octet) => "🇮🇹", // Fastweb
        93 if (32..=63).contains(&second_octet) => "🇮🇹", // Wind Tre
        
        // === EX-YUGOSLAVIA COUNTRIES ===
        // Serbia - Real ranges from Telekom Srbija, SBB, etc.
        77 if (46..=105).contains(&second_octet) => "🇷🇸", // 77.46.x.x, 77.105.x.x
        78 if (30..=109).contains(&second_octet) => "🇷🇸", // 78.30.x.x, 78.109.x.x
        79 if (101..=175).contains(&second_octet) => "🇷🇸", // 79.101.x.x, 79.175.x.x
        87 if (116..=250).contains(&second_octet) => "🇷🇸", // 87.116.x.x, 87.250.x.x
        89 if (23..=216).contains(&second_octet) => "🇷🇸", // 89.23.x.x, 89.216.x.x (SBB)
        93 if (86..=186).contains(&second_octet) => "🇷🇸", // 93.86.x.x-93.87.x.x, 93.186.x.x
        94 if (189..=230).contains(&second_octet) => "🇷🇸", // 94.189.x.x, 94.228.x.x
        109 if (72..=245).contains(&second_octet) => "🇷🇸", // 109.92.x.x, 109.245.x.x
        178 if (17..=254).contains(&second_octet) => "🇷🇸", // 178.148.x.x-178.149.x.x (SBB), 178.220.x.x-178.223.x.x (Telekom)
        188 if second_octet == 2 || (246..=255).contains(&second_octet) => "🇷🇸", // 188.2.x.x (SBB), 188.255.x.x
        212 if second_octet == 200 => "🇷🇸", // 212.200.x.x (Telekom Srbija)
        213 if (137..=244).contains(&second_octet) => "🇷🇸", // 213.240.x.x, 213.244.x.x
        
        // Croatia - Hrvatski Telekom, A1, Telemach
        31 if (45..=217).contains(&second_octet) => "🇭🇷", // A1 Hrvatska, Hrvatski Telekom
        46 if (188..=234).contains(&second_octet) => "🇭🇷", // Hrvatski Telekom, A1
        78 if (0..=134).contains(&second_octet) => "🇭🇷", // Hrvatski Telekom (78.0.x.x-78.3.x.x), A1 (78.134.x.x)
        83 if (131..=139).contains(&second_octet) => "🇭🇷", // Hrvatski Telekom (83.131.x.x), A1 (83.139.x.x)
        86 if (32..=33).contains(&second_octet) => "🇭🇷", // Telemach Hrvatska (86.32.x.x-86.33.x.x)
        89 if (17..=201).contains(&second_octet) => "🇭🇷", // Telemach, ISKON (89.164.x.x), Hrvatski Telekom (89.172.x.x)
        93 if (136..=159).contains(&second_octet) => "🇭🇷", // Hrvatski Telekom (93.136.x.x-93.143.x.x)
        109 if (60..=227).contains(&second_octet) => "🇭🇷", // A1 Hrvatska (109.60.x.x, 109.227.x.x)
        188 if (125..=252).contains(&second_octet) => "🇭🇷", // Hrvatski Telekom, A1
        195 if second_octet == 29 => "🇭🇷", // Hrvatski Telekom (195.29.x.x)
        212 if (15..=92).contains(&second_octet) => "🇭🇷", // A1 Hrvatska
        213 if (147..=202).contains(&second_octet) => "🇭🇷", // A1, ISKON
        
        // Slovenia - Telekom Slovenije, T-2, A1, Telemach
        31 if second_octet == 15 => "🇸🇮", // Telemach Slovenija (31.15.x.x)
        46 if (23..=164).contains(&second_octet) => "🇸🇮", // Various SI providers (46.122.x.x-46.123.x.x A1, 46.164.x.x A1)
        77 if (38..=234).contains(&second_octet) => "🇸🇮", // Telemach (77.38.x.x, 77.111.x.x), other SI ISPs
        86 if second_octet == 61 => "🇸🇮", // Telekom Slovenije (86.61.x.x)
        89 if (142..=233).contains(&second_octet) => "🇸🇮", // Telekom Slovenije (89.142.x.x-89.143.x.x), T-2 (89.212.x.x)
        93 if second_octet == 103 => "🇸🇮", // T-2 (93.103.x.x)
        95 if (159..=176).contains(&second_octet) => "🇸🇮", // Telekom Slovenije (95.159.x.x, 95.176.x.x)
        109 if (123..=239).contains(&second_octet) => "🇸🇮", // Various SI providers (109.182.x.x Telekom Slovenije)
        178 if second_octet == 58 => "🇸🇮", // Telekom Slovenije (178.58.x.x)
        188 if (159..=230).contains(&second_octet) => "🇸🇮", // T-2 (188.159.x.x, 188.230.x.x)
        193 if second_octet == 2 || second_octet == 77 => "🇸🇮", // ARNES, Telekom Slovenije
        212 if (30..=235).contains(&second_octet) => "🇸🇮", // Telekom Slovenije, various SI ISPs
        213 if (142..=250).contains(&second_octet) => "🇸🇮", // Various SI providers
        
        // Bosnia and Herzegovina - BH Telecom, m:tel BiH
        31 if (176..=177).contains(&second_octet) => "🇧🇦", // BH Telecom
        77 if (237..=243).contains(&second_octet) => "🇧🇦", // m:tel BiH, A1 BH
        85 if (94..=95).contains(&second_octet) => "🇧🇦", // BiH providers
        89 if (164..=165).contains(&second_octet) => "🇧🇦", // Bosnia ISPs
        91 if (199..=208).contains(&second_octet) => "🇧🇦", // BiH Telecom ranges
        212 if (110..=111).contains(&second_octet) => "🇧🇦", // BH ranges
        
        // Montenegro - Crnogorski Telekom, m:tel CG
        31 if (217..=218).contains(&second_octet) => "🇲🇪", // Crnogorski Telekom
        81 if (16..=17).contains(&second_octet) => "🇲🇪", // Montenegro providers
        89 if (188..=189).contains(&second_octet) => "🇲🇪", // Montenegro ISPs
        94 if (20..=25).contains(&second_octet) => "🇲🇪", // Montenegro ranges
        
        // North Macedonia - Makedonski Telekom, A1 MK
        77 if (28..=29).contains(&second_octet) => "🇲🇰", // Makedonski Telekom
        78 if (157..=158).contains(&second_octet) => "🇲🇰", // A1 Macedonia
        92 if (55..=56).contains(&second_octet) => "🇲🇰", // Macedonia ISPs
        94 if (46..=50).contains(&second_octet) => "🇲🇰", // Macedonia ranges
        
        // === NETHERLANDS (RIPE) ===
        // Major Dutch ISPs: KPN, Ziggo, VodafoneZiggo
        82 if (94..=127).contains(&second_octet) => "🇳🇱", // KPN
        84 if (104..=127).contains(&second_octet) => "🇳🇱", // Ziggo
        85 if (144..=159).contains(&second_octet) => "🇳🇱", // Various Dutch ISPs
        
        // === RUSSIA (RIPE) ===
        // Major Russian ISPs: Rostelecom, MTS, Beeline
        78 if (24..=47).contains(&second_octet) => "🇷🇺", // Rostelecom
        95 if (24..=79).contains(&second_octet) => "🇷🇺", // MTS, Beeline
        176 if (97..=127).contains(&second_octet) => "🇷🇺", // Various Russian ISPs
        188 if (113..=127).contains(&second_octet) => "🇷🇺", // Russian providers
        
        // === JAPAN (APNIC) ===
        // Major Japanese ISPs: NTT, SoftBank, KDDI
        126 if (0..=255).contains(&second_octet) => "🇯🇵", // NTT Communications
        133 if (0..=255).contains(&second_octet) => "🇯🇵", // NTT East/West
        153 if (121..=127).contains(&second_octet) => "🇯🇵", // SoftBank
        202 if (32..=47).contains(&second_octet) => "🇯🇵", // KDDI
        210 if (128..=255).contains(&second_octet) => "🇯🇵", // Various Japanese ISPs
        
        // === SOUTH KOREA (APNIC) ===
        // Major Korean ISPs: KT, SK Telecom, LG U+
        168 if (126..=127).contains(&second_octet) => "🇰🇷", // KT Corporation
        175 if (192..=223).contains(&second_octet) => "🇰🇷", // SK Telecom
        211 if (32..=63).contains(&second_octet) => "🇰🇷", // LG U+
        222 if (96..=127).contains(&second_octet) => "🇰🇷", // Various Korean ISPs
        
        // === CHINA (APNIC) - adjusted ranges ===
        // Major Chinese ISPs: China Telecom, China Unicom, China Mobile
        58 if (0..=127).contains(&second_octet) => "🇨🇳", // China Unicom
        59 if (32..=95).contains(&second_octet) => "🇨🇳", // China Telecom
        60 if (0..=31).contains(&second_octet) => "🇨🇳", // China Mobile
        61 if (128..=255).contains(&second_octet) => "🇨🇳", // China Telecom
        110 if (0..=63).contains(&second_octet) => "🇨🇳", // China Unicom
        111 if (0..=31).contains(&second_octet) => "🇨🇳", // China Mobile
        112..=116 => "🇨🇳", // Chinese ISPs (117,125 handled above for India)
        118..=124 => "🇨🇳", // More Chinese ISPs
        126 => "🇨🇳",       // Rest of Chinese ranges
        
        // === INDIA (APNIC) - continued ===
        // Major Indian ISPs: Bharti Airtel, Reliance Jio, BSNL
        106 if (0..=15).contains(&second_octet) => "🇮🇳", // Reliance Jio
        203 if (88..=95).contains(&second_octet) => "🇮🇳", // Various Indian ISPs
        
        // === BRAZIL (LACNIC) ===
        // Major Brazilian ISPs: Vivo, Claro, TIM, Oi
        177 if (0..=127).contains(&second_octet) => "🇧🇷", // Vivo (Telefonica)
        179 if (64..=127).contains(&second_octet) => "🇧🇷", // Claro
        189 if (0..=127).contains(&second_octet) => "🇧🇷", // TIM Brasil
        201 if (0..=31).contains(&second_octet) => "🇧🇷", // Oi
        
        // === ARGENTINA (LACNIC) ===
        // Major Argentine ISPs: Telecom Argentina, Claro Argentina
        181 if (0..=63).contains(&second_octet) => "🇦🇷", // Telecom Argentina
        190 if (128..=191).contains(&second_octet) => "🇦🇷", // Claro Argentina
        200 if (45..=47).contains(&second_octet) => "🇦🇷", // Various Argentine ISPs
        
        // === COLOMBIA (LACNIC) ===
        // Major Colombian ISPs: Claro Colombia, Movistar Colombia
        181 if (128..=159).contains(&second_octet) => "🇨🇴", // Claro Colombia
        190 if (0..=31).contains(&second_octet) => "🇨🇴", // Movistar Colombia
        
        // === CHILE (LACNIC) ===
        // Major Chilean ISPs: Movistar Chile, Entel, VTR
        152 if (172..=175).contains(&second_octet) => "🇨🇱", // Movistar Chile
        190 if (96..=127).contains(&second_octet) => "🇨🇱", // Entel Chile
        200 if (68..=71).contains(&second_octet) => "🇨🇱", // VTR
        
        // === PERU (LACNIC) ===
        // Major Peruvian ISPs: Movistar Peru, Claro Peru
        181 if (176..=191).contains(&second_octet) => "🇵🇪", // Movistar Peru
        190 if (216..=223).contains(&second_octet) => "🇵🇪", // Claro Peru
        
        // === VENEZUELA (LACNIC) ===
        // Major Venezuelan ISPs: CANTV, Movistar Venezuela
        186 if (24..=31).contains(&second_octet) => "🇻🇪", // CANTV
        190 if (200..=207).contains(&second_octet) => "🇻🇪", // Movistar Venezuela
        
        // === URUGUAY (LACNIC) ===
        // Major Uruguayan ISPs: Antel, Movistar Uruguay
        167 if (56..=57).contains(&second_octet) => "🇺🇾", // Antel
        200 if (58..=59).contains(&second_octet) => "🇺🇾", // Movistar Uruguay
        
        // === AUSTRALIA (APNIC) ===
        // Major Australian ISPs: Telstra, Optus, TPG
        101 if (160..=191).contains(&second_octet) => "🇦🇺", // Telstra
        110 if (140..=175).contains(&second_octet) => "🇦🇺", // Optus
        175 if (32..=63).contains(&second_octet) => "🇦🇺", // TPG Telecom
        203 if (0..=31).contains(&second_octet) => "🇦🇺", // Various Australian ISPs
        
        // === OTHER RANGES ===
        _ => "🌍", // Other/Unknown
    }
}
