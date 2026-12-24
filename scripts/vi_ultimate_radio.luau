-- VI Ultimate Radio by vzlslvt - in-game menu (VISE + ui_kit).
-- Opens with F8 (or the gamepad combo from gui_pad in vi_ultimate_radio.toml).
-- The native vi_ultimate_radio.asi publishes viradio:state and accepts viradio:cmd.

local UI = require("ui_kit")
local Draw = require("ui_kit_draw")

local state = {
    source = "",
    label = "",
    mode = "auto",
    station = "VZLSLVT RADIO",
    title = "",
    artist = "",
    status = "idle",
    hotkey = "F8",
    pad = "LB+DPAD_UP",
    autostart = true,
    pause_on_start = true,
    vol_car = 100,
    vol_portable = 100,
    in_car = false,
    volume = 100,
    bass_shake = true,
    bass_motion_blur = true,
    bass_fg_fix = true,
    frame_gen = false,
    bass_shake_threshold = 20,
    bass_shake_strength = 85,
    bass_shake_buzz = 60,
    bass_susp_strength = 100,
    bass_boost_db = 0,
    volume_bar = true,
    wheel_help = true,
    hair_wind = false,
    hair_bass = true,
    hair_mode = "swirl",
    hair_strength = 100,
    hair_swirl = 70,
    hair_updraft = 0,
    bass_deform = true,
    bass_deform_strength = 75,
    debug_log = false,
    lang = "en",
    sources = {},
    procs = {},
    procs_sig = "",
    procs_open = false,
}

local CYR_FONT = {
    file = "vi_ultimate_radio_font.png",
    name = "vi_ultimate_radio_font",
    width = 2048, height = 1024,
    size = 60, line = 81, ascent = 65, descent = 16, pad = 2, cap_top = 25, cap = 42,
    faces = {
        plain = {
            32, 0, 0, 20, 85, -2, 16, 33, 21, 0, 21, 85, -2, 17,
            34, 43, 0, 28, 85, -2, 24, 35, 72, 0, 39, 85, -2, 35,
            36, 112, 0, 36, 85, -2, 32, 37, 149, 0, 53, 85, -2, 49,
            38, 203, 0, 52, 85, -2, 48, 39, 256, 0, 18, 85, -2, 14,
            40, 275, 0, 22, 85, -2, 18, 41, 298, 0, 22, 85, -2, 18,
            42, 321, 0, 29, 85, -2, 25, 43, 351, 0, 45, 85, -2, 41,
            44, 397, 0, 17, 85, -2, 13, 45, 415, 0, 28, 85, -2, 24,
            46, 444, 0, 17, 85, -2, 13, 47, 462, 0, 27, 85, -2, 23,
            48, 490, 0, 36, 85, -2, 32, 49, 527, 0, 36, 85, -2, 32,
            50, 564, 0, 36, 85, -2, 32, 51, 601, 0, 36, 85, -2, 32,
            52, 638, 0, 36, 85, -2, 32, 53, 675, 0, 36, 85, -2, 32,
            54, 712, 0, 36, 85, -2, 32, 55, 749, 0, 36, 85, -2, 32,
            56, 786, 0, 36, 85, -2, 32, 57, 823, 0, 36, 85, -2, 32,
            58, 860, 0, 17, 85, -2, 13, 59, 878, 0, 17, 85, -2, 13,
            60, 896, 0, 45, 85, -2, 41, 61, 942, 0, 45, 85, -2, 41,
            62, 988, 0, 45, 85, -2, 41, 63, 1034, 0, 31, 85, -2, 27,
            64, 1066, 0, 61, 85, -2, 57, 65, 1128, 0, 43, 85, -2, 39,
            66, 1172, 0, 38, 85, -2, 34, 67, 1211, 0, 41, 85, -2, 37,
            68, 1253, 0, 46, 85, -2, 42, 69, 1300, 0, 34, 85, -2, 30,
            70, 1335, 0, 33, 85, -2, 29, 71, 1369, 0, 45, 85, -2, 41,
            72, 1415, 0, 47, 85, -2, 43, 73, 1463, 0, 20, 85, -2, 16,
            74, 1484, 0, 25, 85, -2, 21, 75, 1510, 0, 39, 85, -2, 35,
            76, 1550, 0, 32, 85, -2, 28, 77, 1583, 0, 58, 85, -2, 54,
            78, 1642, 0, 49, 85, -2, 45, 79, 1692, 0, 49, 85, -2, 45,
            80, 1742, 0, 38, 85, -2, 34, 81, 1781, 0, 49, 85, -2, 45,
            82, 1831, 0, 40, 85, -2, 36, 83, 1872, 0, 36, 85, -2, 32,
            84, 1909, 0, 35, 85, -2, 31, 85, 1945, 0, 45, 85, -2, 41,
            86, 1991, 0, 41, 85, -2, 37, 87, 0, 86, 60, 85, -2, 56,
            88, 61, 86, 39, 85, -2, 35, 89, 101, 86, 37, 85, -2, 33,
            90, 139, 86, 38, 85, -2, 34, 91, 178, 86, 22, 85, -2, 18,
            92, 201, 86, 27, 85, -2, 23, 93, 229, 86, 22, 85, -2, 18,
            94, 252, 86, 45, 85, -2, 41, 95, 298, 86, 29, 85, -2, 25,
            96, 328, 86, 20, 85, -2, 16, 97, 349, 86, 35, 85, -2, 31,
            98, 385, 86, 39, 85, -2, 35, 99, 425, 86, 32, 85, -2, 28,
            100, 458, 86, 39, 85, -2, 35, 101, 498, 86, 35, 85, -2, 31,
            102, 534, 86, 23, 85, -2, 19, 103, 558, 86, 39, 85, -2, 35,
            104, 598, 86, 38, 85, -2, 34, 105, 637, 86, 19, 85, -2, 15,
            106, 657, 86, 19, 85, -2, 15, 107, 677, 86, 34, 85, -2, 30,
            108, 712, 86, 19, 85, -2, 15, 109, 732, 86, 56, 85, -2, 52,
            110, 789, 86, 38, 85, -2, 34, 111, 828, 86, 39, 85, -2, 35,
            112, 868, 86, 39, 85, -2, 35, 113, 908, 86, 39, 85, -2, 35,
            114, 948, 86, 25, 85, -2, 21, 115, 974, 86, 29, 85, -2, 25,
            116, 1004, 86, 24, 85, -2, 20, 117, 1029, 86, 38, 85, -2, 34,
            118, 1068, 86, 33, 85, -2, 29, 119, 1102, 86, 47, 85, -2, 43,
            120, 1150, 86, 32, 85, -2, 28, 121, 1183, 86, 33, 85, -2, 29,
            122, 1217, 86, 31, 85, -2, 27, 123, 1249, 86, 22, 85, -2, 18,
            124, 1272, 86, 18, 85, -2, 14, 125, 1291, 86, 22, 85, -2, 18,
            126, 1314, 86, 45, 85, -2, 41, 160, 1360, 86, 20, 85, -2, 16,
            171, 1381, 86, 34, 85, -2, 30, 187, 1416, 86, 34, 85, -2, 30,
            1025, 1451, 86, 34, 85, -2, 30, 1105, 1486, 86, 35, 85, -2, 31,
            8211, 1522, 86, 34, 85, -2, 30, 8212, 1557, 86, 64, 85, -2, 60,
            8230, 1622, 86, 48, 85, -2, 44, 8470, 1671, 86, 71, 85, -2, 67,
            8226, 1743, 86, 28, 85, -2, 24, 8216, 1772, 86, 18, 85, -2, 14,
            8217, 1791, 86, 18, 85, -2, 14, 8220, 1810, 86, 27, 85, -2, 23,
            8221, 1838, 86, 27, 85, -2, 23, 1040, 1866, 86, 43, 85, -2, 39,
            1041, 1910, 86, 38, 85, -2, 34, 1042, 1949, 86, 38, 85, -2, 34,
            1043, 1988, 86, 32, 85, -2, 28, 1044, 0, 172, 46, 85, -2, 42,
            1045, 47, 172, 34, 85, -2, 30, 1046, 82, 172, 56, 85, -2, 52,
            1047, 139, 172, 36, 85, -2, 32, 1048, 176, 172, 49, 85, -2, 45,
            1049, 226, 172, 49, 85, -2, 45, 1050, 276, 172, 39, 85, -2, 35,
            1051, 316, 172, 44, 85, -2, 40, 1052, 361, 172, 58, 85, -2, 54,
            1053, 420, 172, 47, 85, -2, 43, 1054, 468, 172, 49, 85, -2, 45,
            1055, 518, 172, 47, 85, -2, 43, 1056, 566, 172, 38, 85, -2, 34,
            1057, 605, 172, 41, 85, -2, 37, 1058, 647, 172, 35, 85, -2, 31,
            1059, 683, 172, 38, 85, -2, 34, 1060, 722, 172, 48, 85, -2, 44,
            1061, 771, 172, 39, 85, -2, 35, 1062, 811, 172, 49, 85, -2, 45,
            1063, 861, 172, 44, 85, -2, 40, 1064, 906, 172, 61, 85, -2, 57,
            1065, 968, 172, 63, 85, -2, 59, 1066, 1032, 172, 46, 85, -2, 42,
            1067, 1079, 172, 51, 85, -2, 47, 1068, 1131, 172, 39, 85, -2, 35,
            1069, 1171, 172, 41, 85, -2, 37, 1070, 1213, 172, 65, 85, -2, 61,
            1071, 1279, 172, 39, 85, -2, 35, 1072, 1319, 172, 35, 85, -2, 31,
            1073, 1355, 172, 39, 85, -2, 35, 1074, 1395, 172, 36, 85, -2, 32,
            1075, 1432, 172, 27, 85, -2, 23, 1076, 1460, 172, 37, 85, -2, 33,
            1077, 1498, 172, 35, 85, -2, 31, 1078, 1534, 172, 49, 85, -2, 45,
            1079, 1584, 172, 31, 85, -2, 27, 1080, 1616, 172, 39, 85, -2, 35,
            1081, 1656, 172, 39, 85, -2, 35, 1082, 1696, 172, 34, 85, -2, 30,
            1083, 1731, 172, 36, 85, -2, 32, 1084, 1768, 172, 46, 85, -2, 42,
            1085, 1815, 172, 39, 85, -2, 35, 1086, 1855, 172, 39, 85, -2, 35,
            1087, 1895, 172, 39, 85, -2, 35, 1088, 1935, 172, 39, 85, -2, 35,
            1089, 1975, 172, 32, 85, -2, 28, 1090, 2008, 172, 29, 85, -2, 25,
            1091, 0, 258, 33, 85, -2, 29, 1092, 34, 258, 45, 85, -2, 41,
            1093, 80, 258, 32, 85, -2, 28, 1094, 113, 258, 40, 85, -2, 36,
            1095, 154, 258, 38, 85, -2, 34, 1096, 193, 258, 52, 85, -2, 48,
            1097, 246, 258, 53, 85, -2, 49, 1098, 300, 258, 39, 85, -2, 35,
            1099, 340, 258, 47, 85, -2, 43, 1100, 388, 258, 34, 85, -2, 30,
            1101, 423, 258, 32, 85, -2, 28, 1102, 456, 258, 53, 85, -2, 49,
            1103, 510, 258, 34, 85, -2, 30,
        },
        bold = {
            32, 0, 345, 21, 85, -2, 17, 33, 22, 345, 24, 85, -2, 20,
            34, 47, 345, 34, 85, -2, 30, 35, 82, 345, 40, 85, -2, 36,
            36, 123, 345, 39, 85, -2, 35, 37, 163, 345, 56, 85, -2, 52,
            38, 220, 345, 55, 85, -2, 51, 39, 276, 345, 22, 85, -2, 18,
            40, 299, 345, 26, 85, -2, 22, 41, 326, 345, 26, 85, -2, 22,
            42, 353, 345, 31, 85, -2, 27, 43, 385, 345, 46, 85, -2, 42,
            44, 432, 345, 20, 85, -2, 16, 45, 453, 345, 28, 85, -2, 24,
            46, 482, 345, 20, 85, -2, 16, 47, 503, 345, 31, 85, -2, 27,
            48, 535, 345, 39, 85, -2, 35, 49, 575, 345, 39, 85, -2, 35,
            50, 615, 345, 39, 85, -2, 35, 51, 655, 345, 39, 85, -2, 35,
            52, 695, 345, 39, 85, -2, 35, 53, 735, 345, 39, 85, -2, 35,
            54, 775, 345, 39, 85, -2, 35, 55, 815, 345, 39, 85, -2, 35,
            56, 855, 345, 39, 85, -2, 35, 57, 895, 345, 39, 85, -2, 35,
            58, 935, 345, 20, 85, -2, 16, 59, 956, 345, 20, 85, -2, 16,
            60, 977, 345, 46, 85, -2, 42, 61, 1024, 345, 46, 85, -2, 42,
            62, 1071, 345, 46, 85, -2, 42, 63, 1118, 345, 30, 85, -2, 26,
            64, 1149, 345, 61, 85, -2, 57, 65, 1211, 345, 46, 85, -2, 42,
            66, 1258, 345, 42, 85, -2, 38, 67, 1301, 345, 41, 85, -2, 37,
            68, 1343, 345, 48, 85, -2, 44, 69, 1392, 345, 36, 85, -2, 32,
            70, 1429, 345, 35, 85, -2, 31, 71, 1465, 345, 47, 85, -2, 43,
            72, 1513, 345, 50, 85, -2, 46, 73, 1564, 345, 23, 85, -2, 19,
            74, 1588, 345, 31, 85, -2, 27, 75, 1620, 345, 43, 85, -2, 39,
            76, 1664, 345, 35, 85, -2, 31, 77, 1700, 345, 61, 85, -2, 57,
            78, 1762, 345, 51, 85, -2, 47, 79, 1814, 345, 50, 85, -2, 46,
            80, 1865, 345, 41, 85, -2, 37, 81, 1907, 345, 50, 85, -2, 46,
            82, 1958, 345, 43, 85, -2, 39, 83, 2002, 345, 38, 85, -2, 34,
            84, 0, 431, 39, 85, -2, 35, 85, 40, 431, 47, 85, -2, 43,
            86, 88, 431, 44, 85, -2, 40, 87, 133, 431, 64, 85, -2, 60,
            88, 198, 431, 43, 85, -2, 39, 89, 242, 431, 40, 85, -2, 36,
            90, 283, 431, 40, 85, -2, 36, 91, 324, 431, 26, 85, -2, 22,
            92, 351, 431, 30, 85, -2, 26, 93, 382, 431, 26, 85, -2, 22,
            94, 409, 431, 46, 85, -2, 42, 95, 456, 431, 29, 85, -2, 25,
            96, 486, 431, 23, 85, -2, 19, 97, 510, 431, 36, 85, -2, 32,
            98, 547, 431, 41, 85, -2, 37, 99, 589, 431, 33, 85, -2, 29,
            100, 623, 431, 41, 85, -2, 37, 101, 665, 431, 36, 85, -2, 32,
            102, 702, 431, 27, 85, -2, 23, 103, 730, 431, 41, 85, -2, 37,
            104, 772, 431, 40, 85, -2, 36, 105, 813, 431, 21, 85, -2, 17,
            106, 835, 431, 21, 85, -2, 17, 107, 857, 431, 38, 85, -2, 34,
            108, 896, 431, 21, 85, -2, 17, 109, 918, 431, 59, 85, -2, 55,
            110, 978, 431, 40, 85, -2, 36, 111, 1019, 431, 41, 85, -2, 37,
            112, 1061, 431, 41, 85, -2, 37, 113, 1103, 431, 41, 85, -2, 37,
            114, 1145, 431, 28, 85, -2, 24, 115, 1174, 431, 30, 85, -2, 26,
            116, 1205, 431, 27, 85, -2, 23, 117, 1233, 431, 40, 85, -2, 36,
            118, 1274, 431, 37, 85, -2, 33, 119, 1312, 431, 52, 85, -2, 48,
            120, 1365, 431, 37, 85, -2, 33, 121, 1403, 431, 36, 85, -2, 32,
            122, 1440, 431, 33, 85, -2, 29, 123, 1474, 431, 26, 85, -2, 22,
            124, 1501, 431, 24, 85, -2, 20, 125, 1526, 431, 26, 85, -2, 22,
            126, 1553, 431, 46, 85, -2, 42, 160, 1600, 431, 21, 85, -2, 17,
            171, 1622, 431, 39, 85, -2, 35, 187, 1662, 431, 39, 85, -2, 35,
            1025, 1702, 431, 36, 85, -2, 32, 1105, 1739, 431, 36, 85, -2, 32,
            8211, 1776, 431, 34, 85, -2, 30, 8212, 1811, 431, 64, 85, -2, 60,
            8230, 1876, 431, 59, 85, -2, 55, 8470, 1936, 431, 76, 85, -2, 72,
            8226, 2013, 431, 29, 85, -2, 25, 8216, 0, 517, 21, 85, -2, 17,
            8217, 22, 517, 21, 85, -2, 17, 8220, 44, 517, 34, 85, -2, 30,
            8221, 79, 517, 34, 85, -2, 30, 1040, 114, 517, 46, 85, -2, 42,
            1041, 161, 517, 43, 85, -2, 39, 1042, 205, 517, 42, 85, -2, 38,
            1043, 248, 517, 35, 85, -2, 31, 1044, 284, 517, 51, 85, -2, 47,
            1045, 336, 517, 36, 85, -2, 32, 1046, 373, 517, 64, 85, -2, 60,
            1047, 438, 517, 38, 85, -2, 34, 1048, 477, 517, 51, 85, -2, 47,
            1049, 529, 517, 51, 85, -2, 47, 1050, 581, 517, 43, 85, -2, 39,
            1051, 625, 517, 48, 85, -2, 44, 1052, 674, 517, 61, 85, -2, 57,
            1053, 736, 517, 50, 85, -2, 46, 1054, 787, 517, 50, 85, -2, 46,
            1055, 838, 517, 50, 85, -2, 46, 1056, 889, 517, 41, 85, -2, 37,
            1057, 931, 517, 41, 85, -2, 37, 1058, 973, 517, 39, 85, -2, 35,
            1059, 1013, 517, 41, 85, -2, 37, 1060, 1055, 517, 54, 85, -2, 50,
            1061, 1110, 517, 43, 85, -2, 39, 1062, 1154, 517, 53, 85, -2, 49,
            1063, 1208, 517, 48, 85, -2, 44, 1064, 1257, 517, 65, 85, -2, 61,
            1065, 1323, 517, 68, 85, -2, 64, 1066, 1392, 517, 49, 85, -2, 45,
            1067, 1442, 517, 58, 85, -2, 54, 1068, 1501, 517, 41, 85, -2, 37,
            1069, 1543, 517, 41, 85, -2, 37, 1070, 1585, 517, 68, 85, -2, 64,
            1071, 1654, 517, 42, 85, -2, 38, 1072, 1697, 517, 36, 85, -2, 32,
            1073, 1734, 517, 41, 85, -2, 37, 1074, 1776, 517, 39, 85, -2, 35,
            1075, 1816, 517, 29, 85, -2, 25, 1076, 1846, 517, 41, 85, -2, 37,
            1077, 1888, 517, 36, 85, -2, 32, 1078, 1925, 517, 55, 85, -2, 51,
            1079, 1981, 517, 33, 85, -2, 29, 1080, 0, 603, 42, 85, -2, 38,
            1081, 43, 603, 42, 85, -2, 38, 1082, 86, 603, 38, 85, -2, 34,
            1083, 125, 603, 40, 85, -2, 36, 1084, 166, 603, 51, 85, -2, 47,
            1085, 218, 603, 41, 85, -2, 37, 1086, 260, 603, 41, 85, -2, 37,
            1087, 302, 603, 41, 85, -2, 37, 1088, 344, 603, 41, 85, -2, 37,
            1089, 386, 603, 33, 85, -2, 29, 1090, 420, 603, 31, 85, -2, 27,
            1091, 452, 603, 36, 85, -2, 32, 1092, 489, 603, 51, 85, -2, 47,
            1093, 541, 603, 37, 85, -2, 33, 1094, 579, 603, 43, 85, -2, 39,
            1095, 623, 603, 40, 85, -2, 36, 1096, 664, 603, 56, 85, -2, 52,
            1097, 721, 603, 58, 85, -2, 54, 1098, 780, 603, 43, 85, -2, 39,
            1099, 824, 603, 53, 85, -2, 49, 1100, 878, 603, 38, 85, -2, 34,
            1101, 917, 603, 33, 85, -2, 29, 1102, 951, 603, 57, 85, -2, 53,
            1103, 1009, 603, 38, 85, -2, 34,
        },
    },
}

local CYR_INDEX: { [string]: { [number]: number } } = {}
for fname, g in pairs(CYR_FONT.faces) do
    local map: { [number]: number } = {}
    for i = 1, #g, 7 do map[g[i]] = i end
    CYR_INDEX[fname] = map
end
local cyr_pic: any = nil
local cyr_pic_tried = false

local function cyr_picture(): any
    if cyr_pic == nil and not cyr_pic_tried then
        cyr_pic_tried = true
        cyr_pic = Draw.picture(CYR_FONT.file, CYR_FONT.name)
    end
    return cyr_pic
end

local function cyr_codes(text: string): { number }
    local out: { number } = {}
    local i, n = 1, #text
    while i <= n do
        local b = string.byte(text, i)
        local code, extra = b, 0
        if b >= 0xF0 then
            code, extra = b - 0xF0, 3
        elseif b >= 0xE0 then
            code, extra = b - 0xE0, 2
        elseif b >= 0xC0 then
            code, extra = b - 0xC0, 1
        end
        for k = 1, extra do
            local c = string.byte(text, i + k) or 0x80
            code = code * 64 + (c - 0x80)
        end
        table.insert(out, code)
        i += 1 + extra
    end
    return out
end

local function cyr_face(face: string?): string
    if face == "bold" or face == "heavy" then return "bold" end
    return "plain"
end

local function cyr_glyph(face: string, code: number): (number?, number)
    local map = CYR_INDEX[face] or CYR_INDEX.plain
    local g = CYR_FONT.faces[face] or CYR_FONT.faces.plain
    local i = map[code]
    if i == nil and code == 0xA0 then i = map[32] end
    if i == nil then i = map[63] end
    if i == nil then return nil, 0 end
    return i, g[i + 6]
end

local function cyr_codes_width(cs: { number }, face: string, scale: number, tracking: number?): number
    local w = 0
    for _, code in ipairs(cs) do
        local _, adv = cyr_glyph(face, code)
        w += adv
    end
    return w * scale + (tracking or 0) * math.max(0, #cs - 1)
end

local function cyr_measure(text: string, size: number?, face: string?, tracking: number?): number
    local s = size or 24
    local sc = s / CYR_FONT.size
    local f = cyr_face(face)
    return cyr_codes_width(cyr_codes(text), f, sc, tracking)
end

local function cyr_wrap(text: string, face: string, max_w: number, track: number?): { { number } }
    local t = track or 0
    local lines: { { number } } = {}
    local _, space = cyr_glyph(face, 32)
    for para in string.gmatch(text .. "\n", "(.-)\n") do
        local line: { number } = {}
        local lw = 0
        for word in string.gmatch(para, "%S+") do
            local wc = cyr_codes(word)
            local ww = t * math.max(0, #wc - 1)
            for _, code in ipairs(wc) do
                local _, adv = cyr_glyph(face, code)
                ww += adv
            end
            if #line > 0 and lw + space + 2 * t + ww > max_w then
                table.insert(lines, line)
                line, lw = {}, 0
            end
            if #line > 0 then
                table.insert(line, 32)
                lw += space + 2 * t
            end
            for _, code in ipairs(wc) do
                table.insert(line, code)
            end
            lw += ww
        end
        table.insert(lines, line)
    end
    return lines
end

local function cyr_cut(cs: { number }, face: string, max_w: number, extra: number?): { number }
    local more = extra or 0
    local _, dots = cyr_glyph(face, 0x2026)
    local total = 0
    for _, code in ipairs(cs) do
        local _, adv = cyr_glyph(face, code)
        total += adv + more
    end
    if total - more <= max_w then return cs end
    local w, out = 0, {}
    for _, code in ipairs(cs) do
        local _, adv = cyr_glyph(face, code)
        if w + adv + more + dots > max_w then break end
        w += adv + more
        table.insert(out, code)
    end
    while #out > 0 and out[#out] == 32 do
        table.remove(out)
    end
    table.insert(out, 0x2026)
    return out
end

local function cyr_draw_line(cs: { number }, face: string, x: number, y: number, scale: number, color: any, tracking: number?, pic: any)
    local g = CYR_FONT.faces[face] or CYR_FONT.faces.plain
    local tw, th = CYR_FONT.width, CYR_FONT.height
    local pen = x
    for _, code in ipairs(cs) do
        local i = cyr_glyph(face, code)
        if i ~= nil then
            local adv = g[i + 6]
            if code ~= 32 and code ~= 0xA0 then
                local gx, gy, gw, gh, xoff = g[i + 1], g[i + 2], g[i + 3], g[i + 4], g[i + 5]
                Draw.image(pic, pen + xoff * scale, y - CYR_FONT.pad * scale, gw * scale, gh * scale, color,
                    { gx / tw, gy / th, (gx + gw) / tw, (gy + gh) / th })
            end
            pen += adv * scale + (tracking or 0)
        end
    end
end

local orig_text = Draw.text
local orig_measure = Draw.measure

local function cyr_text(text: string, x: number, y: number, opts: any?, pic: any): (number, number)
    local o = opts or {}
    local size = o.size or 24
    local scale = size / CYR_FONT.size
    local face = cyr_face(o.face or o.bold)
    local line_h = 72 * scale + (o.line_gap or 0)
    if o.capline then
        y -= (CYR_FONT.cap_top - CYR_FONT.pad) * scale
    end
    local lines: { { number } }
    if o.wrap ~= nil then
        lines = cyr_wrap(text, face, o.wrap / scale, (o.tracking or 0) / scale)
    else
        lines = { cyr_codes(text) }
        if o.max_width ~= nil then
            lines[1] = cyr_cut(lines[1], face, o.max_width / scale, (o.tracking or 0) / scale)
        end
    end
    local widest = 0
    local color = o.color or { 255, 255, 255, 1 }
    for n, cs in ipairs(lines) do
        local w = cyr_codes_width(cs, face, scale, o.tracking)
        widest = math.max(widest, w)
        local lx = x
        if o.align == "center" then
            lx = x - w / 2
        elseif o.align == "right" then
            lx = x - w
        end
        local ly = y + (n - 1) * line_h
        if not o.measure then
            cyr_draw_line(cs, face, lx, ly, scale, color, o.tracking, pic)
        end
    end
    return widest, #lines * line_h - (o.line_gap or 0)
end

local function wants_cyr(text: string): boolean
    if state.lang == "ru" then return true end
    for i = 1, #text do
        if string.byte(text, i) >= 0x80 then return true end
    end
    return false
end

Draw.measure = function(text: string, size: number?, face: string?, tracking: number?): number
    if wants_cyr(text) then
        local pic = cyr_picture()
        if pic ~= nil then
            return cyr_measure(text, size, face, tracking)
        end
    end
    return orig_measure(text, size, face, tracking)
end

Draw.text = function(text: string, x: number, y: number, opts: any?): (number, number)
    if wants_cyr(text) then
        local pic = cyr_picture()
        if pic ~= nil then
            return cyr_text(text, x, y, opts, pic)
        end
    end
    return orig_text(text, x, y, opts)
end

local KEY_OPTIONS = { "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F5", "F4", "F3", "OFF" }
local PAD_OPTIONS = { "LB+DPAD_UP", "LB+DPAD_DOWN", "LB+DPAD_LEFT", "LB+DPAD_RIGHT", "RB+DPAD_UP", "LS", "RS", "OFF" }
local GROUP_TITLES = {
    desktop = "Desktop apps",
    browser = "Browsers (web players)",
    ["local"] = "Local players",
    custom = "Custom players",
}
local SETTINGS_TAB = 2 -- tabs: 1 Menu, 2 Settings, 3 Bass, 4 Controls, 5 Help, 6 Sources
local BASS_TAB = 3
local CONTROLS_TAB = 4
local SOURCES_TAB = 6

local function send(payload: { [string]: any })
    if type(vise) == "table" and type(vise.events) == "table" and type(vise.events.emit) == "function" then
        pcall(vise.events.emit, "viradio:cmd", payload)
    end
end

local function find_option(options: { string }, value: string): number
    for i, v in ipairs(options) do
        if v == value then return i end
    end
    return 1
end

local T: (string, any) -> string = nil

-- Cuts a UTF-8 string to max_chars characters (the utf8 library is not available in VISE Luau).
local function cut_utf8(s: string, max_chars: number): string
    local n, i, len = 0, 1, #s
    while i <= len do
        local b = string.byte(s, i)
        local step = if b < 0x80 then 1 elseif b < 0xE0 then 2 elseif b < 0xF0 then 3 else 4
        n += 1
        if n > max_chars then return string.sub(s, 1, i - 1) .. "…" end
        i += step
    end
    return s
end

local function now_line(): string
    if state.title == nil or state.title == "" then
        local label = if state.label ~= nil and state.label ~= "" then state.label else (if T ~= nil then T("no_source") else "no source")
        return label .. " (" .. (state.status or (if T ~= nil then T("idle") else "idle")) .. ")"
    end
    local artist = if state.artist ~= nil and state.artist ~= "" then " - " .. state.artist else ""
    return cut_utf8(state.title .. artist, 36)
end

local function help_topic(label: string, body: string, id: string?): any
    return UI.action(label, nil, { desc = body, id = id })
end

local sources_page_list: any = nil
local page: any = nil
local sources_list: any = nil
local settings_list: any = nil
local bass_list: any = nil
local controls_list: any = nil
local help_list: any = nil
local rebuild: () -> () = nil
local rebuild_pending = false
local rebuild_next = 0
local deform_reset: () -> () = nil
-- Forward declaration: hair helpers below read bass_shake at runtime; the table is created later.
local bass_shake: any = nil
local menu_blocked = false
-- Gameplay and frontend control actions are disabled every tick from the ASI (all actions of the game's
-- control map, groups 0 and 2, the same native VISE's own menu uses with p2 = true). ui_kit reads raw
-- keyboard/gamepad input, so the F8 page keeps working while the game receives nothing.
local function block_menu_input(open: boolean)
    if open then
        send({ cmd = "input_block" })
        if not menu_blocked then
            menu_blocked = true
            if type(vise.log) == "function" then vise.log("menu: game controls blocked (input map, groups 0 and 2)") end
        end
    elseif menu_blocked then
        menu_blocked = false
        if type(vise.log) == "function" then vise.log("menu: game controls restored") end
    end
end

-- ---------------------------------------------------------------------------------------------
-- Language (English / Русский) and localized menu rows
-- ---------------------------------------------------------------------------------------------
local LANG_LABELS = { en = "English", ru = "Русский" }

local TR: { [string]: { [string]: string } } = {
    en = {
        title = "VI Ultimate Radio",
        tab_menu = "Menu", tab_settings = "Settings", tab_bass = "Bass", tab_controls = "Controls", tab_help = "Help", tab_sources = "Sources",
        ui_default = "Default", ui_higher = "Higher", ui_lower = "Lower", ui_on = "On", ui_off = "Off",
        author = "Author", by = "by vzlslvt  -  1.1.5", config_file = "Config file", config_path = "plugins/vi_ultimate_radio.toml",
        not_selected = "not selected", not_running = "off", auto_tag = "[auto]", car_tag = "[car]", foot_tag = "[on foot]",
        no_source = "no source", idle = "idle",
        menu_station = "Station", menu_source = "Source", menu_volume = "Volume", menu_now = "Now playing",
        menu_transport = "Transport", menu_play = "Play", menu_pause = "Pause", menu_next = "Next", menu_prev = "Previous",
        menu_play_d = "Resume playback.",
        menu_pause_d = "Pause playback.",
        menu_next_d = "Next track. Ctrl+Right, wheel + B.",
        menu_prev_d = "Previous track. Ctrl+Left, wheel + X.",
        menu_choose_source = "Choose source...",
        menu_choose_source_d = "Open the Sources tab.",
        menu_launch = "Launch player",
        menu_launch_d = "Launch or focus the selected player.",
        menu_settings_hdr = "Settings",
        menu_bass = "Bass settings...",
        menu_bass_d = "Shake, buzz, blur, boost, deformation.",
        menu_controls = "Controls...",
        menu_controls_d = "Keyboard and gamepad controls.",
        menu_hair = "Hair settings...",
        menu_hair_d = "Experimental hair effect near the car.",
        menu_all = "All settings...",
        menu_all_d = "Hotkeys, volume, language, diagnostics.",
        menu_language = "Language: %s",
        menu_language_d = "English / Русский, saved to config.",
        src_current = "Current", src_auto = "Auto",
        src_auto_d = "Follow the active player.",
        src_use = "Use %s.",
        src_any = "Any running app",
        src_any_d = "Pick a running program as the source.",
        procs_hdr = "Running apps",
        procs_back = "Back",
        procs_back_d = "Back to the source list.",
        procs_refresh = "Refresh",
        procs_refresh_d = "Look for running apps again.",
        procs_empty = "Nothing found",
        procs_sound = "sound",
        procs_pick = "Use as source.",
        group_desktop = "Desktop apps", group_browser = "Browsers", group_local = "Local players", group_custom = "Custom players", group_process = "Picked app",
        set_lang = "Language / Язык",
        set_lang_d = "Menu language. Default: English.",
        set_autostart = "Autostart",
        set_autostart_d = "Start with the game. Default: On.",
        set_autostart_on = "launches automatically.",
        set_autostart_off = "start it manually.",
        set_pause = "Pause on start",
        set_pause_d = "Pause at start. Default: On.",
        set_pause_on = "music waits for the station.",
        set_pause_off = "keeps playing outside the station.",
        set_key = "Menu key",
        set_key_d = "Menu key. Default: F8.",
        set_pad = "Menu pad",
        set_pad_d = "Menu pad. Default: LB+DPAD_UP.",
        set_vol_hdr = "Station volume",
        set_vol_car = "In car, %",
        set_vol_car_d = "Car radio volume. Default: 100%.",
        set_vol_car_up = "louder in the car.",
        set_vol_car_down = "quieter; 0% mutes them.",
        set_vol_foot = "On foot, %",
        set_vol_foot_d = "On foot volume. Default: 100%.",
        set_vol_foot_up = "louder on foot.",
        set_vol_foot_down = "quieter; 0% mutes.",
        set_hud_hdr = "On-screen hints",
        set_volbar = "Volume bar",
        set_volbar_d = "Bar under the track. Default: On.",
        set_volbar_on = "bar shows while the radio wheel is open.",
        set_volbar_off = "bar is hidden.",
        set_wheel_help = "Wheel controls",
        set_wheel_help_d = "Wheel controls window. Default: On.",
        set_wheel_help_on = "controls window is shown.",
        set_wheel_help_off = "controls window is hidden.",
        set_bass_hdr = "Bass",
        set_bass = "Bass shake & boost",
        set_bass_d = "Open the Bass tab: shake, buzz, boost and deformation.",
        set_diag_hdr = "Diagnostics",
        set_log = "Debug log",
        set_log_d = "Extra debug log lines. Default: Off.",
        set_log_on = "diagnostics in the log.",
        set_log_off = "no extra log lines.",
        bass_hdr_shake = "Bass shake",
        bass_shake = "Bass shake",
        bass_shake_d = "Shake from bass. Default: On.",
        bass_shake_on = "body and camera shake with bass.",
        bass_shake_off = "no shake.",
        bass_thr = "Threshold, %",
        bass_thr_d = "Shake start level. Default: 20%.",
        bass_thr_up = "only loud bass shakes (calmer).",
        bass_thr_down = "shakes at quieter bass (sensitive).",
        bass_str = "Strength, %",
        bass_str_d = "Shake strength. Default: 85%.",
        bass_str_up = "stronger shake (max 100%).",
        bass_str_down = "weaker; 0% turns it off.",
        bass_susp = "Suspension, %",
        bass_susp_d = "Beat-synced visual body heave (vertex-only). Default: 100% (range 25-125%).",
        bass_susp_up = "stronger visual heave.",
        bass_susp_down = "weaker; minimum 25% (no physics force).",
        bass_buzz = "Fast buzz, %",
        bass_buzz_d = "Fast panel buzz. Default: 60%.",
        bass_buzz_up = "more frequent and stronger.",
        bass_buzz_down = "smoother; 0% turns it off.",
        bass_blur = "Motion blur",
        bass_blur_d = "Blur while shaking. Default: On.",
        bass_blur_on = "camera motion smears naturally.",
        bass_blur_off = "no motion blur.",
        bass_boost_hdr = "Bass boost",
        bass_boost = "Bass boost, dB",
        bass_boost_d = "Low-shelf boost + limiter. Default: 0 dB.",
        bass_boost_up = "more low end, up to +12 dB.",
        bass_boost_down = "less boost; 0 dB = off.",
        bass_boost_keys = "Boost hotkeys", bass_boost_keys_v = "Ctrl+Shift+Up / Down",
        bass_deform_hdr = "Body deformation",
        bass_deform = "Body deform",
        bass_deform_d = "Panels flex with bass. Default: On.",
        bass_deform_on = "roof, bonnet, doors breathe.",
        bass_deform_off = "body stays rigid.",
        bass_deform_str = "Deform, %",
        bass_deform_str_d = "Panel flex depth. Default: 75%.",
        bass_deform_str_up = "deeper, up to ~2 cm at 100%.",
        bass_deform_str_down = "subtler; 0% turns it off.",
        controls_hdr_keys = "Keyboard",
        controls_hdr_pad = "Gamepad",
        ctl_menu = "Mod menu",
        ctl_menu_d = "Open or close this menu.",
        ctl_vol = "Station volume",
        ctl_vol_d = "Tap: 5%. Hold: smooth sweep.",
        ctl_tracks = "Next / prev track",
        ctl_tracks_d = "Next or previous song.",
        ctl_boost = "Bass boost",
        ctl_boost_d = "Low-shelf +0..+12 dB; hold repeats.",
        ctl_pad_menu = "Mod menu",
        ctl_pad_menu_d = "Open or close this menu.",
        ctl_wheel_kb = "Radio wheel",
        ctl_wheel_kb_d = "Hold to open the radio wheel.",
        ctl_wheel = "Radio wheel",
        ctl_wheel_d = "Hold to open the radio wheel.",
        ctl_pad_vol = "Wheel volume",
        ctl_pad_vol_d = "Wheel + LT/RT: 5% per tap, hold sweeps.",
        ctl_pad_tracks = "Next / prev track",
        ctl_pad_tracks_d = "Wheel + B / X: next / previous song.",
        wheel_title = "VI Ultimate Radio", wheel_vol = "Volume", wheel_track = "Track", wheel_menu = "Mod menu",
        wheel_plus = "Wheel + ",
        hair_hdr = "Hair effect (experimental)",
        hair_wind = "Hair effect",
        hair_wind_d = "Experimental hair shake near the car.",
        hair_wind_on = "hair reacts to the bass.",
        hair_wind_off = "hair effect is off.",
        hair_bass = "Bass reactive",
        hair_bass_d = "Scale the effect with the bass.",
        hair_bass_on = "strength follows the bass.",
        hair_bass_off = "steady strength.",
        hair_reset = "Reset hair effect",
        hair_reset_d = "Restore default hair settings.",
        hair_info_radius = "Radius", hair_info_radius_v = "1.5 m full, fades to 5 m; closed door x0.2; crouch x2.",
        hair_info_tip = "Tip", hair_info_tip_v = "Long or wavy hair, no hat.",
        hair_info_how = "Status", hair_info_how_v = "Experimental, off by default.",
        help_hdr_about = "About",
        help_about = "About", help_about_b = "by vzlslvt, v1.1.5. One station for any player on this PC. Engine base: c4k3ss (MIT).",
        help_hdr_sources = "Sources",
        help_browsers = "Browsers", help_browsers_b = "Browser playing SoundCloud, YouTube Music or VK.",
        help_local = "Local", help_local_b = "MP3/FLAC players with Windows media keys: WMP, AIMP, VLC...",
        help_auto = "Auto", help_auto_b = "Follows the active media session.",
        help_custom = "Custom", help_custom_b = "custom_sources in TOML: id|Label|exe|smtc-id.",
        help_anyproc = "Any running app", help_anyproc_b = "F8 > Sources > Any running app: pick a playing program.",
        help_hdr_controls = "Controls",
        help_menu = "Menu", help_menu_b = "Press %s or %s to open this menu.",
        help_skip = "Skip", help_skip_b = "Ctrl+Right / Ctrl+Left; pad: wheel + B / X.",
        help_hdr_volume = "Volume",
        help_vol = "Volume", help_vol_b = "Ctrl+Up / Ctrl+Down; pad: wheel + LT / RT. Car: all stations; on foot: this station.",
        help_volkeys = "Volume keys", help_volkeys_b = "Ctrl+Up / Ctrl+Down, or wheel + LT / RT.",
        help_hdr_bass = "Bass",
        help_bass = "Shake", help_bass_b = "Bass rumbles the body and camera. Tune in the Bass tab.",
        help_boost = "Boost", help_boost_b = "Low-shelf +0..+12 dB with limiter. Ctrl+Shift+Up / Down.",
        help_deform = "Deformation", help_deform_b = "Panels flex with bass; restored when the bass stops.",
        help_hdr_hair = "Hair",
        help_hair = "Hair", help_hair_b = "Experimental, off by default (hair_shake_root in TOML).",
        help_hdr_defaults = "Defaults",
        help_defaults = "Defaults",
        help_defaults_b = "Bass: On, 20%, 85%, susp 100%, 60%, blur, 0 dB. Deform: On, 75%. Vol 100%. F8, LB+DPAD_UP.",
    },
    ru = {
        title = "VI Ultimate Radio",
        tab_menu = "Меню", tab_settings = "Настройки", tab_bass = "Бас", tab_controls = "Управление", tab_help = "Справка", tab_sources = "Источники",
        ui_default = "По умолчанию", ui_higher = "Больше", ui_lower = "Меньше", ui_on = "Вкл", ui_off = "Выкл",
        author = "Автор", by = "от vzlslvt  -  1.1.5", config_file = "Файл конфигурации", config_path = "plugins/vi_ultimate_radio.toml",
        not_selected = "не выбран", not_running = "выкл", auto_tag = "[авто]", car_tag = "[в машине]", foot_tag = "[пешком]",
        no_source = "нет источника", idle = "ожидание",
        menu_station = "Станция", menu_source = "Источник", menu_volume = "Громкость", menu_now = "Сейчас играет",
        menu_transport = "Управление", menu_play = "Играть", menu_pause = "Пауза", menu_next = "Следующий", menu_prev = "Предыдущий",
        menu_play_d = "Продолжить воспроизведение.",
        menu_pause_d = "Пауза.",
        menu_next_d = "Следующий трек. Ctrl+Right, колесо + B.",
        menu_prev_d = "Предыдущий трек. Ctrl+Left, колесо + X.",
        menu_choose_source = "Выбрать источник...",
        menu_choose_source_d = "Открыть вкладку «Источники».",
        menu_launch = "Запустить плеер",
        menu_launch_d = "Запустить плеер или развернуть окно.",
        menu_settings_hdr = "Настройки",
        menu_bass = "Настройки баса...",
        menu_bass_d = "Тряска, дребезг, размытие, буст, кузов.",
        menu_controls = "Управление...",
        menu_controls_d = "Управление: клавиатура и геймпад.",
        menu_hair = "Настройки волос...",
        menu_hair_d = "Экспериментальный эффект волос у машины.",
        menu_all = "Все настройки...",
        menu_all_d = "Клавиши, громкость, язык, диагностика.",
        menu_language = "Язык: %s",
        menu_language_d = "English / Русский, сохраняется.",
        src_current = "Текущий", src_auto = "Авто",
        src_auto_d = "Следовать за активным плеером.",
        src_use = "Источник: %s.",
        src_any = "Любая программа",
        src_any_d = "Выбрать запущенную программу как источник.",
        procs_hdr = "Запущенные программы",
        procs_back = "Назад",
        procs_back_d = "Назад к списку источников.",
        procs_refresh = "Обновить",
        procs_refresh_d = "Найти программы заново.",
        procs_empty = "Ничего не найдено",
        procs_sound = "звук",
        procs_pick = "Сделать источником.",
        group_desktop = "Приложения", group_browser = "Браузеры", group_local = "Локальные", group_custom = "Свои плееры", group_process = "Своя программа",
        set_lang = "Язык / Language",
        set_lang_d = "Язык меню (English).",
        set_autostart = "Автозапуск",
        set_autostart_d = "Запуск с игрой (Вкл).",
        set_autostart_on = "запускается сам.",
        set_autostart_off = "запуск вручную.",
        set_pause = "Пауза",
        set_pause_d = "Пауза при старте (Вкл).",
        set_pause_on = "музыка ждёт станцию.",
        set_pause_off = "играет сама по себе.",
        set_key = "Клавиша",
        set_key_d = "Клавиша меню (F8).",
        set_pad = "Геймпад",
        set_pad_d = "Геймпад (LB+DPAD_UP).",
        set_vol_hdr = "Громкость станции",
        set_vol_car = "В машине, %",
        set_vol_car_d = "Радио в машине (100%).",
        set_vol_car_up = "громче в машине.",
        set_vol_car_down = "тише; 0% — без звука.",
        set_vol_foot = "Пешком, %",
        set_vol_foot_d = "Пешком (100%).",
        set_vol_foot_up = "громче пешком.",
        set_vol_foot_down = "тише; 0% — без звука.",
        set_hud_hdr = "Подсказки",
        set_volbar = "Полоса звука",
        set_volbar_d = "Полоса под треком (Вкл).",
        set_volbar_on = "полоска видна при открытом меню радио.",
        set_volbar_off = "полоска скрыта.",
        set_wheel_help = "Окно колеса",
        set_wheel_help_d = "Окно на колесе (Вкл).",
        set_wheel_help_on = "окно с управлением показывается.",
        set_wheel_help_off = "окно с управлением скрыто.",
        set_bass_hdr = "Бас",
        set_bass = "Тряска и усиление баса",
        set_bass_d = "Открыть вкладку «Бас»: тряска, дребезг, буст и деформация.",
        set_diag_hdr = "Диагностика",
        set_log = "Логи",
        set_log_d = "Логи отладки (Выкл).",
        set_log_on = "диагностика в логе.",
        set_log_off = "без лишних записей.",
        bass_hdr_shake = "Тряска от баса",
        bass_shake = "Тряска от баса",
        bass_shake_d = "Тряска от баса (Вкл).",
        bass_shake_on = "кузов и камера трясутся.",
        bass_shake_off = "тряски нет.",
        bass_thr = "Порог, %",
        bass_thr_d = "Порог тряски (20%).",
        bass_thr_up = "реже, нужен громкий бас.",
        bass_thr_down = "чаще, чувствительнее.",
        bass_str = "Сила, %",
        bass_str_d = "Сила тряски (85%).",
        bass_str_up = "сильнее, до 100%.",
        bass_str_down = "слабее; 0% — выкл.",
        bass_susp = "Подвеска, %",
        bass_susp_d = "Визуальная раскачка кузова в темп (только вершины, 100%, 25-125%).",
        bass_susp_up = "сильнее визуально качает кузов.",
        bass_susp_down = "слабее; минимум 25% (без физической силы).",
        bass_buzz = "Дребезг, %",
        bass_buzz_d = "Дребезг (60%).",
        bass_buzz_up = "чаще и сильнее.",
        bass_buzz_down = "плавнее; 0% — выкл.",
        bass_blur = "Размытие",
        bass_blur_d = "Размытие камеры (Вкл).",
        bass_blur_on = "камера смазывается от движения.",
        bass_blur_off = "без размытия.",
        bass_boost_hdr = "Усиление баса",
        bass_boost = "Бас-буст, дБ",
        bass_boost_d = "Буст баса (0 дБ).",
        bass_boost_up = "больше низа, до +12 дБ.",
        bass_boost_down = "меньше; 0 дБ — выкл.",
        bass_boost_keys = "Горячие клавиши буста", bass_boost_keys_v = "Ctrl+Shift+Up / Down",
        bass_deform_hdr = "Деформация кузова",
        bass_deform = "Деформация",
        bass_deform_d = "Деформация кузова (Вкл).",
        bass_deform_on = "крыша, капот, двери «дышат».",
        bass_deform_off = "кузов остаётся жёстким.",
        bass_deform_str = "Деформация, %",
        bass_deform_str_d = "Глубина прогиба (75%).",
        bass_deform_str_up = "глубже, до ~2 см на 100%.",
        bass_deform_str_down = "слабее; 0% — выкл.",
        controls_hdr_keys = "Клавиатура",
        controls_hdr_pad = "Геймпад",
        ctl_menu = "Меню мода",
        ctl_menu_d = "Открыть или закрыть меню.",
        ctl_vol = "Громкость",
        ctl_vol_d = "Нажатие: 5%. Удержание: плавно.",
        ctl_tracks = "Треки",
        ctl_tracks_d = "Трек вперёд или назад.",
        ctl_boost = "Бас-буст",
        ctl_boost_d = "Полка +0..+12 дБ. Удержание повторяет.",
        ctl_pad_menu = "Меню мода",
        ctl_pad_menu_d = "Открыть или закрыть меню.",
        ctl_wheel_kb = "Меню радио",
        ctl_wheel_kb_d = "Удерживать: меню радио игры.",
        ctl_wheel = "Меню радио",
        ctl_wheel_d = "Удерживать: меню радио игры.",
        ctl_pad_vol = "Громкость колеса",
        ctl_pad_vol_d = "Меню радио + LT/RT: 5% за нажатие.",
        ctl_pad_tracks = "Треки",
        ctl_pad_tracks_d = "Меню радио + B / X: треки.",
        wheel_title = "VI Ultimate Radio", wheel_vol = "Громкость", wheel_track = "Трек", wheel_menu = "Меню мода",
        wheel_plus = "Колесо + ",
        hair_hdr = "Эффект волос (экспериментально)",
        hair_wind = "Эффект волос",
        hair_wind_d = "Экспериментальная тряска волос у машины.",
        hair_wind_on = "волосы реагируют на бас.",
        hair_wind_off = "эффект выключен.",
        hair_bass = "Реакция на бас",
        hair_bass_d = "Сила эффекта следует за басом.",
        hair_bass_on = "следует за басом.",
        hair_bass_off = "постоянная сила.",
        hair_reset = "Сброс эффекта волос",
        hair_reset_d = "Вернуть настройки волос по умолчанию.",
        hair_info_radius = "Радиус", hair_info_radius_v = "1.5 м полный, до 5 м затухает; дверь x0.2; присед x2.",
        hair_info_tip = "Совет", hair_info_tip_v = "Длинные или волнистые волосы, без шапки.",
        hair_info_how = "Статус", hair_info_how_v = "Эксперимент, выключен по умолчанию.",
        help_hdr_about = "О моде",
        help_about = "О моде", help_about_b = "VI Ultimate Radio от vzlslvt, 1.1.5. Одна станция для любого плеера на ПК. База движка: c4k3ss (MIT).",
        help_hdr_sources = "Источники",
        help_browsers = "Браузеры", help_browsers_b = "Браузер, где играет SoundCloud, YouTube Music или VK.",
        help_local = "Плееры", help_local_b = "Плееры MP3/FLAC с кнопками Windows: WMP, AIMP, VLC...",
        help_auto = "Авто", help_auto_b = "Следует за активным плеером.",
        help_custom = "Свой", help_custom_b = "custom_sources в TOML: id|Название|exe|smtc-id.",
        help_anyproc = "Любая программа", help_anyproc_b = "F8 > Источники > Любая программа: выбери играющую программу.",
        help_hdr_controls = "Управление",
        help_menu = "Меню", help_menu_b = "Нажми %s или %s, чтобы открыть меню.",
        help_skip = "Треки", help_skip_b = "Ctrl+Right / Ctrl+Left; геймпад: колесо + B / X.",
        help_hdr_volume = "Громкость",
        help_vol = "Звук", help_vol_b = "Ctrl+Up / Ctrl+Down; геймпад: колесо + LT / RT. В машине — все станции, пешком — эта.",
        help_volkeys = "Клавиши громкости", help_volkeys_b = "Ctrl+Up / Ctrl+Down или колесо + LT / RT.",
        help_hdr_bass = "Бас",
        help_bass = "Тряска", help_bass_b = "Бас трясёт кузов и камеру. Настройка — вкладка «Бас».",
        help_boost = "Буст", help_boost_b = "Низкочастотный буст +0..+12 дБ с лимитером. Ctrl+Shift+Up / Down.",
        help_deform = "Кузов", help_deform_b = "Панели гнутся от баса; форма возвращается при остановке.",
        help_hdr_hair = "Волосы",
        help_hair = "Волосы", help_hair_b = "Эксперимент, выключен по умолчанию (hair_shake_root в TOML).",
        help_hdr_defaults = "По умолчанию",
        help_defaults = "По умолчанию",
        help_defaults_b = "Бас: Вкл, 20%, 85%, подвеска 100%, 60%, размытие, 0 дБ. Деформация: Вкл, 75%. Громкость 100%. F8, LB+DPAD_UP.",
    },
}

T = function(key: string, ...: any): string
    local lang = state.lang or "en"
    local tbl = TR[lang] or TR.en
    local s = tbl[key]
    if s == nil then s = TR.en[key] end
    if s == nil then return key end
    if select("#", ...) > 0 then
        local ok, out = pcall(string.format, s, ...)
        if ok then return out end
    end
    return s
end

-- The F8 page draws one sprite per glyph and the game allows 400 sprites a frame: every row keeps a
-- single short line (default included), so the description is never cut off halfway.
local function tip_slider(desc: string, _def: string, _up: string, _down: string): string
    return desc
end

local function tip_toggle(desc: string, _def_on: boolean, _on_txt: string, _off_txt: string): string
    return desc
end

-- E (next tab) also fires the game's own "right" menu action, so switching tabs would change the
-- selected row's value (e.g. flip the language, bump a slider). Ignore row changes right after a
-- tab switch and rebuild the rows to reset the widget.
local menu_clock, last_page_tab, tab_switched_at = 0, 1, -10
local function tab_guard(): boolean
    if UI.input ~= nil and (UI.input.pressed("tab_right") or UI.input.pressed("tab_left")) then
        return true
    end
    return menu_clock - tab_switched_at < 0.25
end
local function on_row(fn: any): any
    return function(...: any)
        if tab_guard() then
            rebuild_pending = true
            rebuild_next = 0
            return
        end
        return fn(...)
    end
end

local function apply_language()
    if page == nil then return end
    page.title = T("title")
    local names = { T("tab_menu"), T("tab_settings"), T("tab_bass"), T("tab_controls"), T("tab_help"), T("tab_sources") }
    for i, nm in ipairs(names) do
        local tab = page.tabs[i]
        if tab ~= nil then
            tab.name = nm
            if tab.list ~= nil then tab.list.title = nm end
        end
    end
end

local function set_language(lang: string)
    if lang ~= "en" and lang ~= "ru" then lang = "en" end
    if state.lang == lang then return end
    state.lang = lang
    send({ cmd = "set", key = "lang", value = lang })
    apply_language()
    if rebuild ~= nil then rebuild() end
end

local function build_menu_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info(state.station or "VI Ultimate Radio", state.status or T("idle")))
    table.insert(rows, UI.info(T("menu_source"), (state.label or T("not_selected")) .. (state.mode == "auto" and ("  " .. T("auto_tag")) or "")))
    table.insert(rows, UI.action(T("menu_now"), nil, { desc = now_line(), id = "menu_now" }))
    table.insert(rows, UI.action(T("menu_play"), function() send({ cmd = "play" }) end, { desc = T("menu_play_d"), id = "menu_play" }))
    table.insert(rows, UI.action(T("menu_pause"), function() send({ cmd = "pause" }) end, { desc = T("menu_pause_d"), id = "menu_pause" }))
    table.insert(rows, UI.action(T("menu_next"), function() send({ cmd = "next" }) end, { desc = T("menu_next_d"), id = "menu_next" }))
    table.insert(rows, UI.action(T("menu_prev"), function() send({ cmd = "prev" }) end, { desc = T("menu_prev_d"), id = "menu_prev" }))
    table.insert(rows, UI.action(T("menu_choose_source"), function()
        if page ~= nil then page:set_tab(SOURCES_TAB) end
    end, { desc = T("menu_choose_source_d"), id = "menu_choose_source" }))
    table.insert(rows, UI.action(T("menu_launch"), function() send({ cmd = "launch", source = state.source }) end, { desc = T("menu_launch_d"), id = "menu_launch" }))
    table.insert(rows, UI.action(T("menu_bass"), function()
        if page ~= nil then page:set_tab(BASS_TAB) end
    end, { desc = T("menu_bass_d"), id = "menu_bass" }))
    table.insert(rows, UI.action(T("menu_controls"), function()
        if page ~= nil then page:set_tab(CONTROLS_TAB) end
    end, { desc = T("menu_controls_d"), id = "menu_controls" }))
    table.insert(rows, UI.action(T("menu_all"), function()
        if page ~= nil then page:set_tab(SETTINGS_TAB) end
    end, { desc = T("menu_all_d"), id = "menu_all" }))
    local cur_lang = state.lang or "en"
    table.insert(rows, UI.action(T("menu_language", LANG_LABELS[cur_lang] or cur_lang), on_row(function()
        set_language(if cur_lang == "ru" then "en" else "ru")
    end), { desc = T("menu_language_d"), id = "menu_language" }))
    return rows
end

local function build_sources_rows(): { any }
    local rows: { any } = {}
    if state.procs_open then
        table.insert(rows, UI.action(T("procs_back"), function()
            state.procs_open = false
            rebuild()
        end, { desc = T("procs_back_d"), id = "procs_back" }))
        table.insert(rows, UI.action(T("procs_refresh"), function()
            send({ cmd = "procs" })
        end, { desc = T("procs_refresh_d"), id = "procs_refresh" }))
        local procs = state.procs or {}
        if #procs == 0 then
            table.insert(rows, UI.info(T("procs_hdr"), T("procs_empty")))
        end
        for _, p in ipairs(procs) do
            local mark = if p.current then " *" else ""
            table.insert(rows, UI.action((p.label or p.exe or "?") .. mark, function()
                send({ cmd = "select_proc", pid = tostring(p.pid) })
                state.procs_open = false
                rebuild_pending = true
                rebuild_next = 0
            end, { id = "proc_" .. tostring(p.pid) }))
        end
        return rows
    end
    table.insert(rows, UI.action(T("src_auto"), function()
        send({ cmd = "select", source = "auto" })
    end, { desc = T("src_auto_d"), id = "src_auto" }))
    table.insert(rows, UI.action(T("src_any"), function()
        state.procs_open = true
        send({ cmd = "procs" })
        rebuild()
    end, { desc = T("src_any_d"), id = "src_any" }))
    for _, s in ipairs(state.sources or {}) do
        local mark = if s.current then "  *" else ""
        local status = if s.running then "" else ("  (" .. T("not_running") .. ")")
        table.insert(rows, UI.action(s.label .. mark .. status, function()
            send({ cmd = "select", source = s.id })
        end, { desc = T("src_use", s.label), id = "src_" .. tostring(s.id) }))
    end
    return rows
end

local function build_settings_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.choice(T("set_lang"), { "English", "Русский" }, if (state.lang or "en") == "ru" then 2 else 1, on_row(function(_, idx)
        set_language(if idx == 2 then "ru" else "en")
    end), { desc = T("set_lang_d"), id = "set_lang" }))
    table.insert(rows, UI.toggle(T("set_autostart"), state.autostart, on_row(function(v)
        send({ cmd = "set", key = "autostart", value = if v then "true" else "false" })
    end), { desc = tip_toggle(T("set_autostart_d"), true, T("set_autostart_on"), T("set_autostart_off")), id = "set_autostart" }))
    table.insert(rows, UI.toggle(T("set_pause"), state.pause_on_start, on_row(function(v)
        send({ cmd = "set", key = "pause_on_start", value = if v then "true" else "false" })
    end), { desc = tip_toggle(T("set_pause_d"), true, T("set_pause_on"), T("set_pause_off")), id = "set_pause" }))
    table.insert(rows, UI.choice(T("set_key"), KEY_OPTIONS, find_option(KEY_OPTIONS, state.hotkey), on_row(function(text)
        send({ cmd = "set", key = "gui_hotkey", value = text })
    end), { desc = T("set_key_d"), id = "set_key" }))
    table.insert(rows, UI.choice(T("set_pad"), PAD_OPTIONS, find_option(PAD_OPTIONS, state.pad), on_row(function(text)
        send({ cmd = "set", key = "gui_pad", value = text })
    end), { desc = T("set_pad_d"), id = "set_pad" }))
    table.insert(rows, UI.slider(T("set_vol_car"), { min = 0, max = 100, step = 5, value = state.vol_car or 100, format = "%d",
        desc = tip_slider(T("set_vol_car_d"), "100%", T("set_vol_car_up"), T("set_vol_car_down")), id = "set_vol_car" }, on_row(function(v)
        send({ cmd = "volume", car = true, value = tostring(math.floor(v)) })
    end)))
    table.insert(rows, UI.slider(T("set_vol_foot"), { min = 0, max = 100, step = 5, value = state.vol_portable or 100, format = "%d",
        desc = tip_slider(T("set_vol_foot_d"), "100%", T("set_vol_foot_up"), T("set_vol_foot_down")), id = "set_vol_foot" }, on_row(function(v)
        send({ cmd = "volume", car = false, value = tostring(math.floor(v)) })
    end)))
    table.insert(rows, UI.header(T("set_hud_hdr")))
    table.insert(rows, UI.toggle(T("set_volbar"), state.volume_bar ~= false, on_row(function(v)
        state.volume_bar = v
        send({ cmd = "set", key = "volume_bar", value = if v then "true" else "false" })
    end), { desc = tip_toggle(T("set_volbar_d"), true, T("set_volbar_on"), T("set_volbar_off")), id = "set_volbar" }))
    table.insert(rows, UI.toggle(T("set_wheel_help"), state.wheel_help ~= false, on_row(function(v)
        state.wheel_help = v
        send({ cmd = "set", key = "wheel_help", value = if v then "true" else "false" })
    end), { desc = tip_toggle(T("set_wheel_help_d"), true, T("set_wheel_help_on"), T("set_wheel_help_off")), id = "set_wheel_help" }))
    table.insert(rows, UI.toggle(T("set_log"), state.debug_log, on_row(function(v)
        state.debug_log = v
    end), { desc = tip_toggle(T("set_log_d"), false, T("set_log_on"), T("set_log_off")), id = "set_log" }))
    return rows
end

local function build_bass_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.toggle(T("bass_shake"), state.bass_shake, on_row(function(v)
        send({ cmd = "set", key = "bass_shake", value = if v then "true" else "false" })
    end), { desc = tip_toggle(T("bass_shake_d"), true, T("bass_shake_on"), T("bass_shake_off")), id = "bass_shake" }))
    table.insert(rows, UI.slider(T("bass_thr"), { min = 0, max = 100, step = 5, value = state.bass_shake_threshold or 20, format = "%d",
        desc = tip_slider(T("bass_thr_d"), "20%", T("bass_thr_up"), T("bass_thr_down")), id = "bass_thr" }, on_row(function(v)
        send({ cmd = "set", key = "bass_shake_threshold", value = tostring(math.floor(v)) })
    end)))
    table.insert(rows, UI.slider(T("bass_str"), { min = 0, max = 100, step = 5, value = state.bass_shake_strength or 85, format = "%d",
        desc = tip_slider(T("bass_str_d"), "85%", T("bass_str_up"), T("bass_str_down")), id = "bass_str" }, on_row(function(v)
        send({ cmd = "set", key = "bass_shake_strength", value = tostring(math.floor(v)) })
    end)))
    table.insert(rows, UI.slider(T("bass_susp"), { min = 25, max = 125, step = 5, value = math.clamp(state.bass_susp_strength or 100, 25, 125), format = "%d",
        desc = tip_slider(T("bass_susp_d"), "100%", T("bass_susp_up"), T("bass_susp_down")), id = "bass_susp" }, on_row(function(v)
        local vv = math.clamp(math.floor(v), 25, 125)
        state.bass_susp_strength = vv
        send({ cmd = "set", key = "bass_susp_strength", value = tostring(vv) })
    end)))
    table.insert(rows, UI.slider(T("bass_buzz"), { min = 0, max = 100, step = 5, value = state.bass_shake_buzz or 60, format = "%d",
        desc = tip_slider(T("bass_buzz_d"), "60%", T("bass_buzz_up"), T("bass_buzz_down")), id = "bass_buzz" }, on_row(function(v)
        send({ cmd = "set", key = "bass_shake_buzz", value = tostring(math.floor(v)) })
    end)))
    table.insert(rows, UI.toggle(T("bass_blur"), state.bass_motion_blur, on_row(function(v)
        send({ cmd = "set", key = "bass_motion_blur", value = if v then "true" else "false" })
    end), { desc = tip_toggle(T("bass_blur_d"), true, T("bass_blur_on"), T("bass_blur_off")), id = "bass_blur" }))
    table.insert(rows, UI.slider(T("bass_boost"), { min = 0, max = 12, step = 1, value = state.bass_boost_db or 0, format = "+%d",
        desc = tip_slider(T("bass_boost_d"), "0 dB", T("bass_boost_up"), T("bass_boost_down")), id = "bass_boost" }, on_row(function(v)
        send({ cmd = "set", key = "bass_boost_db", value = string.format("%.1f", v) })
    end)))
    table.insert(rows, UI.toggle(T("bass_deform"), state.bass_deform, on_row(function(v)
        state.bass_deform = v
        if not v and deform_reset ~= nil then deform_reset() end
    end), { desc = tip_toggle(T("bass_deform_d"), true, T("bass_deform_on"), T("bass_deform_off")), id = "bass_deform" }))
    table.insert(rows, UI.slider(T("bass_deform_str"), { min = 0, max = 100, step = 5, value = state.bass_deform_strength or 75, format = "%d",
        desc = tip_slider(T("bass_deform_str_d"), "75%", T("bass_deform_str_up"), T("bass_deform_str_down")), id = "bass_deform_str" }, on_row(function(v)
        state.bass_deform_strength = math.floor(v)
    end)))
    return rows
end

local function build_controls_rows(): { any }
    local rows: { any } = {}
    local hotkey = state.hotkey or "F8"
    local pad = state.pad or "LB+DPAD_UP"
    table.insert(rows, UI.header(T("controls_hdr_keys")))
    table.insert(rows, UI.action(T("ctl_menu"), nil, { badge = hotkey, desc = T("ctl_menu_d"), id = "ctl_menu" }))
    table.insert(rows, UI.action(T("ctl_vol"), nil, { badge = "Ctrl+Up/Down", desc = T("ctl_vol_d"), id = "ctl_vol" }))
    table.insert(rows, UI.action(T("ctl_tracks"), nil, { badge = "Ctrl+Right/Left", desc = T("ctl_tracks_d"), id = "ctl_tracks" }))
    table.insert(rows, UI.action(T("ctl_boost"), nil, { badge = "Ctrl+Shift+Up/Down", desc = T("ctl_boost_d"), id = "ctl_boost" }))
    table.insert(rows, UI.action(T("ctl_wheel_kb"), nil, { badge = "Left arrow", desc = T("ctl_wheel_kb_d"), id = "ctl_wheel_kb" }))
    table.insert(rows, UI.header(T("controls_hdr_pad")))
    table.insert(rows, UI.action(T("ctl_pad_menu"), nil, { badge = pad, desc = T("ctl_pad_menu_d"), id = "ctl_pad_menu" }))
    table.insert(rows, UI.action(T("ctl_wheel"), nil, { badge = "D-pad Left", desc = T("ctl_wheel_d"), id = "ctl_wheel" }))
    table.insert(rows, UI.action(T("ctl_pad_vol"), nil, { badge = "LT / RT", desc = T("ctl_pad_vol_d"), id = "ctl_pad_vol" }))
    table.insert(rows, UI.action(T("ctl_pad_tracks"), nil, { badge = "B / X", desc = T("ctl_pad_tracks_d"), id = "ctl_pad_tracks" }))
    return rows
end

local function build_help_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, help_topic(T("help_about"), T("help_about_b"), "help_about"))
    table.insert(rows, help_topic(T("help_browsers"), T("help_browsers_b"), "help_browsers"))
    table.insert(rows, help_topic(T("help_local"), T("help_local_b"), "help_local"))
    table.insert(rows, help_topic(T("help_auto"), T("help_auto_b"), "help_auto"))
    table.insert(rows, help_topic(T("help_custom"), T("help_custom_b"), "help_custom"))
    table.insert(rows, help_topic(T("help_anyproc"), T("help_anyproc_b"), "help_anyproc"))
    table.insert(rows, help_topic(T("help_menu"), T("help_menu_b", state.hotkey, state.pad), "help_menu"))
    table.insert(rows, help_topic(T("help_skip"), T("help_skip_b"), "help_skip"))
    table.insert(rows, help_topic(T("help_vol"), T("help_vol_b"), "help_vol"))
    table.insert(rows, help_topic(T("help_bass"), T("help_bass_b"), "help_bass"))
    table.insert(rows, help_topic(T("help_boost"), T("help_boost_b"), "help_boost"))
    table.insert(rows, help_topic(T("help_deform"), T("help_deform_b"), "help_deform"))
    table.insert(rows, help_topic(T("help_defaults"), T("help_defaults_b"), "help_defaults"))
    return rows
end

-- Hair effect near the car (experimental). GTA VI hair is a GPU strand simulation (smh_sim_*)
-- anchored to the ped's skeleton; the ASI (head_bass.rs / hair.rs) oscillates the skeleton with
-- the bass envelope and the strands follow with inertia. The effect is purely motion-based.
local HAIR_MODE_KEYS = { "breeze", "gale", "swirl", "freefall", "storm" }
local HAIR_MODE_LABELS = { "Breeze", "Gale", "Swirl", "Freefall", "Storm" }
local HAIR_DOOR_FULL = 1.5          -- metres from the car doors: full hair effect
local HAIR_DOOR_ZERO = 5.0          -- metres from the car doors: effect fades out
local HAIR_DOOR_CLOSED = 0.2        -- closed door: 5x weaker (1/5)
-- Door handle points in vehicle local space (x right, y forward, z up): FL, FR, RL, RR.
local HAIR_DOOR_POINTS = {
    { -0.85, 0.25, 0.55 },
    { 0.85, 0.25, 0.55 },
    { -0.85, -0.75, 0.55 },
    { 0.85, -0.75, 0.55 },
}
local hair_ctl = {
    clock = 0, last_send = -10, was_on = false,
    near = 0.0, door_open = false, eff = 0.0, bass_gate = 0.0, fluff = 0.0, dbg_t = -10,
    head_bone = -1, head_h = -1.0, ped_mode = -999, crouched = false, stand_h = nil, ped = nil,
}

local function reset_crouch_state()
    hair_ctl.head_bone = -1
    hair_ctl.head_h = -1.0
    hair_ctl.ped_mode = -999
    hair_ctl.crouched = false
    hair_ctl.stand_h = nil
end

local function hair_mode_index(mode: string): number
    for i, v in ipairs(HAIR_MODE_KEYS) do
        if v == mode then return i end
    end
    return 3
end

-- Crouch detection: PED::IS_PED_DUCKING is a no-op stub in 1.0.2.1; _GET_PED_MODE is action mode.
-- GET_ENTITY_BONE_INDEX_BY_NAME takes a u32 joaat hash in 1.0.2.1 (not a string). Measure the head
-- bone height above the ped origin against a slowly learned standing height.
local SKEL_HEAD_HASH = 0x34C53E77
local function hair_is_crouching(ped: any, pz: number): boolean
    if hair_ctl.ped ~= ped then
        hair_ctl.ped = ped
        hair_ctl.stand_h = nil
        hair_ctl.crouched = false
    end
    hair_ctl.head_bone = -1
    hair_ctl.head_h = -1.0
    local okm, mode = pcall(vise.native.call, "PED::_GET_PED_MODE", "h->i32", ped)
    hair_ctl.ped_mode = if okm and type(mode) == "number" then mode else -999
    local okb, bone = pcall(vise.native.call, "ENTITY::GET_ENTITY_BONE_INDEX_BY_NAME", "h,u32->i32", ped, SKEL_HEAD_HASH)
    if not okb or type(bone) ~= "number" or bone < 0 then return false end
    hair_ctl.head_bone = bone
    local okh, hx, hy, hz = pcall(vise.native.call, "ENTITY::GET_WORLD_POSITION_OF_ENTITY_BONE", "h,i32->v3", ped, bone)
    if not okh or type(hz) ~= "number" then return false end
    local h = hz - pz
    hair_ctl.head_h = h
    if h < 0.15 or h > 2.3 then
        hair_ctl.stand_h = nil
        hair_ctl.crouched = false
        return false
    end
    local stand = hair_ctl.stand_h or 0.0
    if stand <= 0.0 then
        stand = h
    elseif hair_ctl.crouched ~= true and h > stand then
        stand = stand + (h - stand) * 0.10
    end
    hair_ctl.stand_h = stand
    local crouched = hair_ctl.crouched == true
    if h < stand - 0.12 then crouched = true
    elseif h > stand - 0.07 then crouched = false end
    hair_ctl.crouched = crouched
    return crouched
end

-- Effective hair wind strength: proximity to the car doors (full <= 1.5 m, fades to 0 at 5 m),
-- open door = full / closed door = 1/5, optional bass reactivity, and x2 while crouching right at
-- the door (<= 1.5 m, on foot).
local function hair_effective_strength(dt: number): (number, number, boolean, number)
    local base = math.clamp((state.hair_strength or 100) / 100, 0, 1)
    local drive = math.clamp(bass_shake.cur * (0.75 + 0.55 * bass_shake.punch), 0.0, 1.0)
    local bass_gate = 1.0
    if state.hair_bass ~= false then
        bass_gate = 0.35 + 0.65 * drive
    end
    local near, door_open, crouch = 0.0, false, 1.0
    if bass_shake.in_car and bass_shake.veh ~= nil then
        near, door_open = 1.0, true
        reset_crouch_state()
        hair_ctl.prox_veh = bass_shake.veh
        hair_ctl.prox_near, hair_ctl.prox_door, hair_ctl.prox_crouch = 1.0, true, 1.0
        hair_ctl.prox_next = hair_ctl.clock + 0.1
    elseif bass_shake.veh == nil then
        reset_crouch_state()
        hair_ctl.prox_veh = nil
        hair_ctl.prox_near, hair_ctl.prox_door, hair_ctl.prox_crouch = 0.0, false, 1.0
    else
        if hair_ctl.prox_veh ~= bass_shake.veh then
            hair_ctl.prox_veh = bass_shake.veh
            hair_ctl.prox_next = 0
            hair_ctl.prox_near, hair_ctl.prox_door, hair_ctl.prox_crouch = 0.0, false, 1.0
        end
        if hair_ctl.clock >= (hair_ctl.prox_next or 0) then
            hair_ctl.prox_next = hair_ctl.clock + 0.1
            local pnear, pdoor, pcrouch = 0.0, false, 1.0
            if type(vise) == "table" and type(vise.native) == "table" and type(vise.native.call) == "function" then
                local okp, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
                local ok1, px, py, pz = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, false)
                if okp and ok1 and type(px) == "number" and type(py) == "number" and type(pz) == "number" then
                    local min_d = 1e9
                    for _, p in ipairs(HAIR_DOOR_POINTS) do
                        local okd, dx, dy, dz = pcall(vise.native.call, "ENTITY::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS", "h,v3->v3", bass_shake.veh, p[1], p[2], p[3])
                        if okd and type(dx) == "number" and type(dy) == "number" and type(dz) == "number" then
                            local ax, ay, az = px - dx, py - dy, pz - dz
                            local d = math.sqrt(ax * ax + ay * ay + az * az)
                            if d < min_d then min_d = d end
                        end
                    end
                    if min_d < 1e8 then
                        local n = math.clamp((HAIR_DOOR_ZERO - min_d) / (HAIR_DOOR_ZERO - HAIR_DOOR_FULL), 0.0, 1.0)
                        pnear = n * n * (3.0 - 2.0 * n)
                        for idx = 0, 3 do
                            local okr, ratio = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO", "h,i32->f32", bass_shake.veh, idx)
                            if okr and type(ratio) == "number" and ratio > 0.15 then
                                pdoor = true
                                break
                            end
                        end
                        if pnear >= 0.999 and ped ~= nil then
                            if hair_is_crouching(ped, pz) then pcrouch = 2.0 end
                        else
                            reset_crouch_state()
                        end
                    else
                        reset_crouch_state()
                    end
                else
                    reset_crouch_state()
                end
            else
                reset_crouch_state()
            end
            hair_ctl.prox_near, hair_ctl.prox_door, hair_ctl.prox_crouch = pnear, pdoor, pcrouch
        end
        near = hair_ctl.prox_near or 0.0
        door_open = hair_ctl.prox_door == true
        crouch = hair_ctl.prox_crouch or 1.0
    end
    local door_gate = if door_open then 1.0 else HAIR_DOOR_CLOSED
    local eff = base * near * door_gate * bass_gate * crouch
    return eff, near, door_open, crouch
end

local function hair_head_bone(): number
    if type(vise) == "table" and type(vise.native) == "table" and type(vise.native.call) == "function" then
        local okp, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
        if okp and ped ~= nil then
            local okb, bone = pcall(vise.native.call, "ENTITY::GET_ENTITY_BONE_INDEX_BY_NAME", "h,u32->i32", ped, SKEL_HEAD_HASH)
            if okb and type(bone) == "number" and bone >= 0 then return math.floor(bone) end
        end
    end
    return -1
end

local function hair_send_state(strength: number, on: boolean)
    -- `strength` is the effective hair drive (base * proximity * door * bass gate * crouch),
    -- already 0..2 (crouch doubles it); the ASI oscillates the skeleton with this envelope.
    send({
        cmd = "hair",
        on = on,
        mode = state.hair_mode or "swirl",
        strength = string.format("%.3f", math.clamp(strength, 0, 3.0)),
        swirl = string.format("%.3f", math.clamp((state.hair_swirl or 70) / 100, 0, 1)),
        updraft = string.format("%.3f", math.clamp((state.hair_updraft or 0) / 100, 0, 1)),
        turb = "0.8",
        env = string.format("%.3f", if on then math.clamp(strength, 0.0, 2.0) else 0.0),
        bone = -1,
    })
end

rebuild = function()
    if sources_list ~= nil then sources_list:set_rows(build_menu_rows()) end
    if settings_list ~= nil then settings_list:set_rows(build_settings_rows()) end
    if bass_list ~= nil then bass_list:set_rows(build_bass_rows()) end
    if controls_list ~= nil then controls_list:set_rows(build_controls_rows()) end
    if help_list ~= nil then help_list:set_rows(build_help_rows()) end
    if sources_page_list ~= nil then sources_page_list:set_rows(build_sources_rows()) end
end

local function apply_state(payload: any)
    if type(payload) ~= "table" then return end
    -- Fields shown as text in the Menu rows: when they change while F8 is open, the rows must be rebuilt,
    -- otherwise the open menu keeps showing the old source / track until it is closed and reopened.
    local old_source, old_label, old_mode = state.source, state.label, state.mode
    local old_station, old_title, old_artist, old_status = state.station, state.title, state.artist, state.status
    local old_in_car = state.in_car
    local old_hotkey, old_pad = state.hotkey, state.pad
    if type(payload.source) == "string" then state.source = payload.source end
    if type(payload.label) == "string" then state.label = payload.label end
    if type(payload.mode) == "string" then state.mode = payload.mode end
    if type(payload.station) == "string" then state.station = payload.station end
    if type(payload.title) == "string" then state.title = payload.title end
    if type(payload.artist) == "string" then state.artist = payload.artist end
    if type(payload.status) == "string" then state.status = payload.status end
    if type(payload.lang) == "string" and (payload.lang == "en" or payload.lang == "ru") and payload.lang ~= state.lang then
        state.lang = payload.lang
        apply_language()
        rebuild_pending = true
    end
    if type(payload.hotkey) == "string" and payload.hotkey ~= "" then state.hotkey = payload.hotkey end
    if type(payload.pad) == "string" and payload.pad ~= "" then state.pad = payload.pad end
    if type(payload.autostart) == "boolean" then state.autostart = payload.autostart end
    if type(payload.pause_on_start) == "boolean" then state.pause_on_start = payload.pause_on_start end
    local vc = tonumber(payload.vol_car)
    if vc ~= nil then state.vol_car = math.floor(vc) end
    local vp = tonumber(payload.vol_portable)
    if vp ~= nil then state.vol_portable = math.floor(vp) end
    local vn = tonumber(payload.volume)
    if vn ~= nil then state.volume = math.floor(vn) end
    if type(payload.bass_shake) == "boolean" then state.bass_shake = payload.bass_shake end
    if type(payload.bass_motion_blur) == "boolean" then state.bass_motion_blur = payload.bass_motion_blur end
    if type(payload.bass_fg_fix) == "boolean" then state.bass_fg_fix = payload.bass_fg_fix end
    if type(payload.frame_gen) == "boolean" then state.frame_gen = payload.frame_gen end
    if type(payload.volume_bar) == "boolean" then state.volume_bar = payload.volume_bar end
    if type(payload.wheel_help) == "boolean" then state.wheel_help = payload.wheel_help end
    local bt = tonumber(payload.bass_shake_threshold)
    if bt ~= nil then state.bass_shake_threshold = math.floor(bt) end
    local bs = tonumber(payload.bass_shake_strength)
    if bs ~= nil then state.bass_shake_strength = math.floor(bs) end
    local bz = tonumber(payload.bass_shake_buzz)
    if bz ~= nil then state.bass_shake_buzz = math.floor(bz) end
    local bsp = tonumber(payload.bass_susp_strength)
    if bsp ~= nil then state.bass_susp_strength = math.clamp(math.floor(bsp), 25, 125) end
    local bb = tonumber(payload.bass_boost_db)
    if bb ~= nil then state.bass_boost_db = math.floor(bb) end
    if type(payload.in_car) == "boolean" then state.in_car = payload.in_car end
    if type(payload.sources) == "table" then state.sources = payload.sources end
    local shown_changed = state.source ~= old_source or state.label ~= old_label or state.mode ~= old_mode
        or state.station ~= old_station or state.title ~= old_title or state.artist ~= old_artist
        or state.status ~= old_status or state.in_car ~= old_in_car
        or state.hotkey ~= old_hotkey or state.pad ~= old_pad
    if shown_changed then rebuild_pending = true end
end

-- Running apps for the "Any running app" picker (viradio:procs from the ASI). Rebuild only when the
-- list actually changed, so a refresh never moves the cursor while the player is choosing.
local function apply_procs(payload: any)
    if type(payload) ~= "table" or type(payload.procs) ~= "table" then return end
    local procs = payload.procs
    local parts = {}
    for _, p in ipairs(procs) do
        parts[#parts + 1] = tostring(p.pid) .. ":" .. tostring(p.label) .. ":" .. tostring(p.audio) .. ":" .. tostring(p.current)
    end
    local sig = table.concat(parts, "|")
    if sig == state.procs_sig then return end
    state.procs_sig = sig
    state.procs = procs
    if state.procs_open then
        rebuild_pending = true
        rebuild_next = 0
    end
end

page = UI.page({ title = "VI Ultimate Radio", tabs = {} })
sources_list = page:add_tab({ name = "Menu", rows = {} })
settings_list = page:add_tab({ name = "Settings", rows = {} })
bass_list = page:add_tab({ name = "Bass", rows = {} })
controls_list = page:add_tab({ name = "Controls", rows = {} })
help_list = page:add_tab({ name = "Help", rows = {} })
sources_page_list = page:add_tab({ name = "Sources", rows = {} })
apply_language()
rebuild()
rebuild_pending = false

-- The volume bar is shown while the radio wheel is open and fades in/out over 0.5 s. Volume changes outside the
-- wheel (Ctrl+Up/Down, F8 sliders) also show it briefly (1.5 s) as before; changes made while the wheel is open
-- rely on the wheel state so the bar hides as soon as the wheel closes. On close the bar fades out over exactly
-- BAR_FADE (0.5 s) from its current opacity; the small wheel controls window fades out over 0.25 s.
local BAR_FADE = 0.5
local WHEEL_HELP_FADE = 0.25
local volume_bar = {
    value = 100, alpha = 0, show_until = -1, time = 0, wheel_open = false, suppress_until = -1,
    fading_out = false, fade_from = 0, fade_t = 0, last_wheel = 0,
}
local wheel_help = { alpha = 0 }

local function apply_volume_event(payload: any)
    if type(payload) ~= "table" then return end
    local v = tonumber(payload.volume)
    if v == nil then return end
    v = math.clamp(v, 0, 100)
    volume_bar.value = v
    if not volume_bar.wheel_open and volume_bar.time >= volume_bar.suppress_until then
        volume_bar.show_until = volume_bar.time + 1.5
        volume_bar.fading_out = false
    end
    state.volume = math.floor(v)
    local vc = tonumber(payload.vol_car)
    if vc ~= nil then state.vol_car = math.floor(vc) end
    local vp = tonumber(payload.vol_portable)
    if vp ~= nil then state.vol_portable = math.floor(vp) end
end

local function apply_wheel_event(payload: any)
    if type(payload) ~= "table" then return end
    local open = payload.open == true
    volume_bar.last_wheel = volume_bar.time
    if volume_bar.wheel_open and not open then
        volume_bar.fading_out = true
        volume_bar.fade_from = volume_bar.alpha
        volume_bar.fade_t = 0
        volume_bar.suppress_until = volume_bar.time + BAR_FADE
    elseif open then
        volume_bar.fading_out = false
    end
    volume_bar.wheel_open = open
    volume_bar.show_until = -1
    local v = tonumber(payload.volume)
    if v ~= nil then
        volume_bar.value = math.clamp(v, 0, 100)
        state.volume = math.floor(volume_bar.value)
    end
    local vc = tonumber(payload.vol_car)
    if vc ~= nil then state.vol_car = math.floor(vc) end
    local vp = tonumber(payload.vol_portable)
    if vp ~= nil then state.vol_portable = math.floor(vp) end
    if type(payload.in_car) == "boolean" then state.in_car = payload.in_car end
end

local TAU = 6.283185307179586
local SHAKE_HASH = -2113511969      -- JOAAT32 0x82065DDF: default_third_person_recoil_shake (confirmed in VI data)
local CAM_BASE = 0.10               -- camera amplitude weight at the smoothed bass level (secondary layer)
local CAM_PUNCH = 0.08              -- extra camera amplitude weight on a kick/808 punch
local CAM_MAX = 0.14                -- hard amplitude cap (the body carries the effect)
local CAM_BUZZ_DEPTH = 0.50         -- fast camera amplitude flutter at Fast buzz 100%
local CAM_OUTSIDE = 0.35            -- camera share on foot near the car (times 1/(1+d/6) and distance fade)
-- Visual suspension heave (vertex-only, no physics force): the F8 "Suspension, %" slider scales a
-- beat-synced vertical offset that the ASI adds to the visual body parts (deform_op `susp`).
-- A damped spring (natural frequency SUSP_NAT_HZ, damping ratio SUSP_DAMPING) drives the heave
-- towards the beat-synced target, so the body starts/stops softly and settles like suspension
-- instead of snapping to a raw sine wave.
local SUSP_TRAVEL = 0.012           -- vertical body heave amplitude at full bass and 100% suspension, m
local SUSP_CARRIER_HZ = 2.2         -- fallback carrier when no confident tempo is known
local SUSP_NAT_HZ = 2.0             -- spring natural frequency, Hz
local SUSP_DAMPING = 0.50           -- spring damping ratio (0 = endless bounce, 1 = critical)
-- Physics wake (no force): PHYSICS::ACTIVATE_PHYSICS(veh) activates the vehicle's physics
-- instance each tick while the bass plays in the car, so the game keeps calling the deformation
-- update (0x52A5E00) on a parked car. It applies no force at all, so bumps and collisions have
-- nothing to add to and door latches are never stressed.
local SUSP_ATTACK = 1.8             -- envelope attack, 1/s
local SUSP_RELEASE = 1.2            -- envelope release, 1/s
local PUNCH_TIME = 0.14             -- seconds (kick envelope for glass/panels)
local NEAR_FULL = 38.0              -- metres: body effect at full strength inside this radius
local NEAR_ZERO = 55.0              -- metres: body effect faded out by here
local RATTLE_START = 0.38           -- smoothed bass level (after threshold/strength) where rattles begin
local RATTLE_RATE = 12.0            -- rattles per second at b=1 / buzz=1

bass_shake = {
    target = 0, cur = 0,
    punch_target = 0, punch = 0,
    sub_target = 0, sub = 0, kick_target = 0, kick = 0, lowmid_target = 0, lowmid = 0,
    click_target = 0, click = 0, beat_target = 0, beat = 0, bpm = 0, conf = 0,
    deform_armed = false, deform_wake = nil,
    cam_amp = 0, body_amp = 0, susp_amp = 0, fg = false, rattle_total = 0,
    clock = 0, last_event = -10,
    cam_started = false, cam_retry_at = 0,
    fps_est = 30, f_shiver = 11, f_buzz = 12, f_susp = 2.2, susp_phase = 0, susp_z = 0.0, susp_vel = 0.0,
    bpm_phase = 0, bpm_pulse = 0, bpm_beat_at = -10, bpm_ok = false,
    bpm_smooth = 0, bpm_hold = 0, prev_beat_target = 0,
    punch_prev = 0, punch_phase = -1, punch_gain = 0, punch_next = 0,
    rattle_frames = 0, rattle_x = 0, rattle_y = 0, rattle_z = 0, rattle_signal = 0.0,
    vis_on = false, active = false,
    veh = nil, in_car = false, near = 0, cam_gate = 0, dist = 1e9,
    warned = false, body_warned = false, wake_blocked = false, wake_logged = false,
    wake_fail_logged = false, wake_retry_at = 0.0,
}

local function hash1(n: number): number
    local s = math.sin(n * 127.1 + 311.7) * 43758.5453123
    return (s - math.floor(s)) * 2.0 - 1.0
end

-- Smooth 1D value noise in [-1, 1]; irregular, non-periodic (unlike a pure sine).
local function noise1(x: number): number
    local i = math.floor(x)
    local f = x - i
    local u = f * f * (3.0 - 2.0 * f)
    return hash1(i) * (1.0 - u) + hash1(i + 1) * u
end

local function apply_bass_event(payload: any)
    if type(payload) ~= "table" then return end
    local a = tonumber(payload.amount)
    if a == nil then return end
    bass_shake.target = math.clamp(a, 0, 1)
    bass_shake.punch_target = math.clamp(tonumber(payload.punch) or 0, 0, 1)
    bass_shake.sub_target = math.clamp(tonumber(payload.sub) or 0, 0, 1)
    bass_shake.kick_target = math.clamp(tonumber(payload.kick) or 0, 0, 1)
    bass_shake.lowmid_target = math.clamp(tonumber(payload.lowmid) or 0, 0, 1)
    bass_shake.click_target = math.clamp(tonumber(payload.click) or 0, 0, 1)
    bass_shake.beat_target = math.clamp(tonumber(payload.beat) or 0, 0, 1)
    bass_shake.bpm = tonumber(payload.bpm) or 0
    bass_shake.conf = math.clamp(tonumber(payload.conf) or 0, 0, 1)
    if type(payload.deform) == "boolean" then bass_shake.deform_armed = payload.deform end
    local wk = tonumber(payload.wake)
    if wk ~= nil and wk ~= 0 then bass_shake.deform_wake = math.floor(wk) end
    bass_shake.last_event = bass_shake.clock
end

-- Force-closes every door/bonnet/boot (including the cargo compartment/trunk, which needs its own native).
-- When the player is on foot, a driver door that is already visibly open (used to get out) is left alone.
local function close_doors(veh: any, in_car_now: boolean)
    if veh == nil then return end
    local handle_valid = vise.native.handle_valid
    if type(handle_valid) ~= "function" then return end
    local ok_h, ok = pcall(handle_valid, veh)
    if not ok_h or not ok then return end
    local ok_ex, exists = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", veh)
    if not ok_ex or exists ~= true then return end
    -- The cargo compartment/trunk has its own door id (5) and native; call it explicitly.
    pcall(vise.native.call, "VEHICLE::_SET_CARGO_COMPARTMENT_OPEN", "h,b,b,i32->", veh, true, false, 0)
    if in_car_now then
        pcall(vise.native.call, "VEHICLE::SET_VEHICLE_DOORS_SHUT", "h,b->", veh, true)
    end
    for idx = 0, 5 do
        local okr, ratio = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO", "h,i32->f32", veh, idx)
        local r = if okr and type(ratio) == "number" then ratio else 0.0
        if idx == 5 or in_car_now or idx ~= 0 or r < 0.15 then
            if r > 0.0005 or idx == 5 then
                pcall(vise.native.call, "VEHICLE::SET_VEHICLE_DOOR_CONTROL", "h,i32,i32,f32->", veh, idx, 0, 0.0)
                pcall(vise.native.call, "VEHICLE::SET_VEHICLE_DOOR_SHUT", "h,i32,b->", veh, idx, true)
            end
        end
    end
end

local function wheel_menu_keys(): string
    local parts: { string } = {}
    local k = state.hotkey or "F8"
    if k ~= "" and k ~= "OFF" then table.insert(parts, k) end
    local p = state.pad or "LB+DPAD_UP"
    if p ~= "" and p ~= "OFF" then table.insert(parts, p) end
    if #parts == 0 then return "OFF" end
    return table.concat(parts, " / ")
end

-- Small controls window shown in the radio wheel for new players (F8 -> Settings -> Wheel controls).
-- Two columns: keyboard and gamepad, so it works for either input.
local function draw_wheel_controls(a: number)
    local plus = T("wheel_plus")
    local rows = {
        { T("wheel_vol"), "Ctrl+Up / Ctrl+Down", plus .. "LT / RT" },
        { T("wheel_track"), "Ctrl+Right / Ctrl+Left", plus .. "B / X" },
        { T("wheel_menu"), state.hotkey or "F8", state.pad or "LB+DPAD_UP" },
    }
    local pad, row_h, gap = 16, 24, 20
    local title_size = Draw.cap_size(12, "condensed")
    local head_size = Draw.cap_size(9.5, "condensed")
    local label_size = Draw.cap_size(12, "plain")
    local key_size = Draw.cap_size(11.5, "condensed")
    local label_w, kb_w, gp_w = 0, 0, 0
    for _, r in ipairs(rows) do
        label_w = math.max(label_w, Draw.measure(r[1], label_size, "plain"))
        kb_w = math.max(kb_w, Draw.measure(r[2], key_size, "condensed", 0.4))
        gp_w = math.max(gp_w, Draw.measure(r[3], key_size, "condensed", 0.4))
    end
    local w = math.max(360, pad * 2 + label_w + gap + kb_w + gap + gp_w)
    local h = pad + 20 + 1 + 8 + 14 + 6 + (#rows * row_h - 4) + pad
    local x, y = UI.anchor("right", w, h, 36)
    local kb_x = x + pad + label_w + gap
    local gp_x = x + w - pad
    Draw.set_alpha(a)
    Draw.round_rect(x, y, w, h, 12, { 255, 255, 255, 0.14 })
    Draw.round_rect(x + 1, y + 1, w - 2, h - 2, 11, { 14, 12, 18, 0.82 })
    Draw.rect(x + pad, y + pad + 2, 3, 14, { 236, 72, 153, 1 })
    Draw.text(string.upper(T("wheel_title")), x + pad + 10, y + pad, {
        size = title_size, face = "condensed", color = { 255, 255, 255, 0.96 }, capline = true, tracking = 1.2,
    })
    Draw.rect(x + pad, y + pad + 20, w - pad * 2, 1, { 255, 255, 255, 0.12 })
    local hy = y + pad + 28
    Draw.text(string.upper(T("controls_hdr_keys")), kb_x, hy, {
        size = head_size, face = "condensed", color = { 255, 255, 255, 0.48 }, capline = true, tracking = 0.9,
    })
    Draw.text(string.upper(T("controls_hdr_pad")), gp_x, hy, {
        size = head_size, face = "condensed", color = { 255, 255, 255, 0.48 }, align = "right", capline = true,
        tracking = 0.9,
    })
    local ry = hy + 17
    for _, r in ipairs(rows) do
        Draw.text(r[1], x + pad, ry, {
            size = label_size, face = "plain", color = { 255, 255, 255, 0.84 }, capline = true,
        })
        Draw.text(r[2], kb_x, ry, {
            size = key_size, face = "condensed", color = { 255, 255, 255, 0.97 }, capline = true, tracking = 0.4,
        })
        Draw.text(r[3], gp_x, ry, {
            size = key_size, face = "condensed", color = { 255, 255, 255, 0.97 }, align = "right", capline = true,
            tracking = 0.4,
        })
        ry += row_h
    end
    Draw.set_alpha(1)
end

if type(vise) == "table" and type(vise.events) == "table" and type(vise.events.on) == "function" then
    vise.events.on("viradio:state", apply_state)
    vise.events.on("viradio:volume", apply_volume_event)
    vise.events.on("viradio:wheel", apply_wheel_event)
    vise.events.on("viradio:bass", apply_bass_event)
    vise.events.on("viradio:procs", apply_procs)
end
if type(vise) == "table" and type(vise.on_unload) == "function" then
    vise.on_unload(function()
        send({ cmd = "vis", on = false })
        send({ cmd = "hair", on = false })
        if deform_reset ~= nil then deform_reset() end
        menu_blocked = false
        if bass_shake.cam_started and type(vise.native) == "table" and type(vise.native.call) == "function" then
            pcall(vise.native.call, "CAMERA::STOP_SCRIPT_GLOBAL_SHAKING", "b->", true)
        end
        bass_shake.cam_started = false
    end)
end
send({ cmd = "emit" })

-- Thin fully rounded volume bar under the radio track-name panel (no background plate) and the small wheel
-- controls window.
UI.hud(function(dt: number)
    volume_bar.time += dt
    -- Watchdog: Rust re-emits the open state every 500 ms while the radio wheel is held. If the events stop
    -- arriving (e.g. a broken event bridge), close the bar locally so it can never stay stuck on screen.
    if volume_bar.wheel_open and volume_bar.time - volume_bar.last_wheel > 1.5 then
        volume_bar.wheel_open = false
        volume_bar.fading_out = true
        volume_bar.fade_from = volume_bar.alpha
        volume_bar.fade_t = 0
        if type(vise.log) == "function" then vise.log("hud: volume bar watchdog closed a stale wheel state") end
    end
    local menu_open = UI.is_open(page)
    local bar_on = state.volume_bar ~= false and not menu_open
    if not bar_on then
        volume_bar.alpha = 0
        volume_bar.fading_out = false
    elseif volume_bar.wheel_open then
        volume_bar.fading_out = false
        volume_bar.alpha = math.min(1, volume_bar.alpha + dt / BAR_FADE)
    elseif volume_bar.fading_out then
        volume_bar.fade_t += dt
        local k = math.clamp(volume_bar.fade_t / BAR_FADE, 0, 1)
        volume_bar.alpha = volume_bar.fade_from * (1 - k)
        if k >= 1 then
            volume_bar.fading_out = false
            volume_bar.alpha = 0
        end
    elseif volume_bar.time <= volume_bar.show_until then
        volume_bar.alpha = math.min(1, volume_bar.alpha + dt / BAR_FADE)
    else
        volume_bar.alpha = math.max(0, volume_bar.alpha - dt / BAR_FADE)
    end
    if bar_on and volume_bar.alpha > 0.001 then
        local w, h = 300, 6
        local x, y = UI.anchor("top", w, h, 320)
        Draw.set_alpha(volume_bar.alpha)
        Draw.round_rect(x, y, w, h, h / 2, { 255, 255, 255, 0.22 })
        local fw = w * math.clamp(volume_bar.value / 100, 0, 1)
        if fw > 0 then
            Draw.round_rect(x, y, fw, h, math.min(h / 2, fw / 2), { 245, 245, 245, 0.95 })
        end
        Draw.set_alpha(1)
    end
    local help_on = state.wheel_help ~= false and volume_bar.wheel_open and not menu_open
    if help_on then
        wheel_help.alpha = math.min(1, wheel_help.alpha + dt / WHEEL_HELP_FADE)
    else
        wheel_help.alpha = math.max(0, wheel_help.alpha - dt / WHEEL_HELP_FADE)
    end
    if wheel_help.alpha > 0.001 then
        draw_wheel_controls(wheel_help.alpha)
    end
end)

local function pad_down(combo: string): boolean
    if combo == nil or combo == "" or combo == "OFF" then return false end
    if type(vise) ~= "table" or type(vise.input) ~= "table" or type(vise.input.pad_is_down) ~= "function" then
        return false
    end
    for part in string.gmatch(combo, "[^+]+") do
        local name = part:match("^%s*(.-)%s*$")
        if name ~= "" then
            local ok, down = pcall(vise.input.pad_is_down, name)
            if not ok or down ~= true then return false end
        end
    end
    return true
end

local function key_down(name: string): boolean
    if name == nil or name == "" or name == "OFF" then return false end
    if type(vise) ~= "table" or type(vise.input) ~= "table" or type(vise.input.is_down) ~= "function" then
        return false
    end
    local ok, down = pcall(vise.input.is_down, name)
    return ok and down == true
end

local prev_key, prev_pad = false, false
local function toggle_menu()
    if page == nil then return end
    if UI.is_open(page) then
        state.procs_open = false
        UI.toggle_open(page)
    else
        rebuild()
        rebuild_pending = false
        UI.toggle_open(page)
    end
end

local natives_ok: boolean? = nil
local function natives_ready(): boolean
    if natives_ok == true then return true end
    if type(vise) ~= "table" or type(vise.native) ~= "table" then return false end
    if type(vise.native.call) ~= "function" or type(vise.native.available) ~= "function" then return false end
    local ok, ready = pcall(vise.native.available)
    if ok and ready == true then
        natives_ok = true
        return true
    end
    return false
end

-- Remembers the player's car and how close we are to it (in car = full, on foot = fades out by NEAR_ZERO).
local function update_shake_target()
    if not natives_ready() then return end
    local handle_valid = vise.native.handle_valid
    if type(handle_valid) ~= "function" then return end
    local ok_p, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok_p then return end
    local ok_hp, ped_ok = pcall(handle_valid, ped)
    if not ok_hp or not ped_ok then return end
    local ok_v, veh = pcall(vise.native.call, "PED::GET_VEHICLE_PED_IS_USING", "h,b->h", ped, false)
    local in_car = false
    if ok_v and veh ~= nil then
        local ok_hv, v_ok = pcall(handle_valid, veh)
        if ok_hv and v_ok then
            local ok_ex, exists = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", veh)
            if ok_ex and exists == true then
                in_car = true
                if bass_shake.veh ~= veh then
                    bass_shake.wake_blocked = false
                    bass_shake.wake_logged = false
                    bass_shake.wake_fail_logged = false
                    bass_shake.wake_retry_at = 0.0
                end
                bass_shake.veh = veh
            end
        end
    end
    local target = bass_shake.veh
    if target ~= nil then
        local ok_h, ok = pcall(handle_valid, target)
        local exists = false
        if ok_h and ok then
            local ok_ex, ex = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", target)
            exists = ok_ex and ex == true
        end
        if not exists then
            bass_shake.veh = nil
            target = nil
        end
    end
    bass_shake.in_car = in_car
    if target == nil then
        bass_shake.near = 0.0
        bass_shake.cam_gate = 0.0
        bass_shake.dist = 1e9
        return
    end
    if in_car then
        bass_shake.near = 1.0
        bass_shake.cam_gate = 1.0
        bass_shake.dist = 0.0
        return
    end
    local ok1, px, py, pz = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, false)
    local ok2, vx, vy, vz = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", target, false)
    if not (ok1 and ok2) or type(px) ~= "number" or type(vx) ~= "number" then
        bass_shake.near = 0.0
        bass_shake.cam_gate = 0.0
        return
    end
    local dx, dy, dz = px - vx, py - vy, pz - vz
    local d = math.sqrt(dx * dx + dy * dy + dz * dz)
    bass_shake.dist = d
    local n = math.clamp((NEAR_ZERO - d) / (NEAR_ZERO - NEAR_FULL), 0.0, 1.0)
    n = n * n * (3.0 - 2.0 * n)
    bass_shake.near = n
    local g = 1.0 / (1.0 + d / 6.0)
    bass_shake.cam_gate = CAM_OUTSIDE * g * n
end

local function update_camera_shake(dt: number)
    local amp_target = math.clamp(bass_shake.cur * (CAM_BASE + CAM_PUNCH * bass_shake.punch), 0.0, CAM_MAX) * bass_shake.cam_gate
    bass_shake.cam_amp += (amp_target - bass_shake.cam_amp) * math.min(1, dt * 8.0)
    if amp_target <= 0.001 and bass_shake.cam_amp < 0.004 then bass_shake.cam_amp = 0.0 end
    if not natives_ready() then return end
    if UI.is_open(page) then return end
    local buzz = math.clamp((state.bass_shake_buzz or 60) / 100, 0, 1)
    local active = bass_shake.cam_amp > 0.006
    -- Amplitude flutter on top of the smooth shake (secondary to the body effect). With frame
    -- generation the flutter is slow (its frequency follows the base fps at a low ratio) and a
    -- rattle is a smooth dip spread over several frames instead of a 1-frame spike the generator
    -- would smear across its interpolated frames.
    local flutter = 1.0 + CAM_BUZZ_DEPTH * buzz * noise1(bass_shake.clock * bass_shake.f_buzz + 7.7)
    if bass_shake.rattle_frames > 0 then
        if bass_shake.fg then
            flutter = flutter + 0.12 * buzz * bass_shake.rattle_z * (bass_shake.rattle_frames / math.max(1, bass_shake.rattle_total))
        else
            flutter = flutter + 0.25 * buzz * bass_shake.rattle_z
        end
    end
    local amp = math.clamp(bass_shake.cam_amp * flutter, 0.002, CAM_MAX)
    if active then
        if state.bass_motion_blur and not bass_shake.fg then
            -- Full motion blur allowed for this update; the camera motion supplies the actual motion.
            -- With frame generation the forced motion blur is skipped (the generator already
            -- interpolates frames and the extra blur turns the shake into smear).
            pcall(vise.native.call, "CAMERA::SET_GAMEPLAY_CAM_MAX_MOTION_BLUR_STRENGTH_THIS_UPDATE", "f32->", 1.0)
        end
        local ok, shaking = pcall(vise.native.call, "CAMERA::IS_SCRIPT_GLOBAL_SHAKING", "->b")
        if not bass_shake.cam_started then
            if bass_shake.clock >= bass_shake.cam_retry_at then
                pcall(vise.native.call, "CAMERA::SHAKE_SCRIPT_GLOBAL", "i32,f32->", SHAKE_HASH, amp)
                local ok2, sh2 = pcall(vise.native.call, "CAMERA::IS_SCRIPT_GLOBAL_SHAKING", "->b")
                if ok2 and sh2 == true then
                    bass_shake.cam_started = true
                else
                    bass_shake.cam_retry_at = bass_shake.clock + 0.5
                    if not bass_shake.warned then
                        bass_shake.warned = true
                        if type(vise.log) == "function" then vise.log("vi_ultimate_radio: SHAKE_SCRIPT_GLOBAL had no effect (metadata hash)") end
                    end
                end
            end
        elseif ok and shaking ~= true and bass_shake.clock >= bass_shake.cam_retry_at then
            -- The metadata shake finished while the bass is still active: start it again (with a small backoff).
            pcall(vise.native.call, "CAMERA::SHAKE_SCRIPT_GLOBAL", "i32,f32->", SHAKE_HASH, amp)
            bass_shake.cam_retry_at = bass_shake.clock + 0.10
        end
        if bass_shake.cam_started then
            pcall(vise.native.call, "CAMERA::_SET_SCRIPT_GLOBAL_SHAKE_AMPLITUDE", "f32->", amp)
        end
    elseif bass_shake.cam_started then
        pcall(vise.native.call, "CAMERA::_SET_SCRIPT_GLOBAL_SHAKE_AMPLITUDE", "f32->", 0.0)
        pcall(vise.native.call, "CAMERA::STOP_SCRIPT_GLOBAL_SHAKING", "b->", true)
        bass_shake.cam_started = false
    end
end

-- Damped spring for the visual body heave: pos/vel in metres and metres/second, target in metres.
-- Integrated in small substeps so the result does not depend on the frame rate; a zero target lets
-- an ongoing bounce settle softly (no snap when the bass stops, F8 opens or the switch turns off).
local function advance_susp(dt: number, target_z: number)
    if not (dt > 0.0001) then return end
    local pos = bass_shake.susp_z or 0.0
    local vel = bass_shake.susp_vel or 0.0
    local w0 = TAU * SUSP_NAT_HZ
    local steps = math.clamp(math.ceil(dt / 0.004), 1, 16)
    local h = dt / steps
    for _ = 1, steps do
        local acc = w0 * w0 * (target_z - pos) - 2.0 * SUSP_DAMPING * w0 * vel
        vel += acc * h
        pos += vel * h
    end
    if pos > 0.05 then pos = 0.05; vel = 0.0
    elseif pos < -0.05 then pos = -0.05; vel = 0.0 end
    if math.abs(pos) < 0.00002 and math.abs(vel) < 0.0005 and math.abs(target_z) < 0.00002 then
        pos = 0.0; vel = 0.0
    end
    bass_shake.susp_z = pos
    bass_shake.susp_vel = vel
end

local function update_body_shake(dt: number)
    -- Global Bass shake switch: the ASI also stops emitting bass events, and here we force the
    -- drive and the visual wave to zero and disable the physics wake; susp_z settles smoothly
    -- (no jump while it is still nonzero).
    local shake_on = state.bass_shake ~= false
    local drive = if shake_on then math.clamp(bass_shake.cur * (0.75 + 0.55 * bass_shake.punch), 0.0, 1.0) else 0.0
    bass_shake.body_amp += (drive - bass_shake.body_amp) * math.min(1, dt * 8.0)
    if drive <= 0.001 and bass_shake.body_amp < 0.004 then bass_shake.body_amp = 0.0 end
    bass_shake.rattle_signal = 0.0
    if bass_shake.rattle_frames > 0 then
        bass_shake.rattle_signal = bass_shake.rattle_z
        if bass_shake.fg then bass_shake.rattle_signal = bass_shake.rattle_signal * (bass_shake.rattle_frames / math.max(1, bass_shake.rattle_total)) end
        bass_shake.rattle_frames -= 1
    end
    -- Visual suspension heave (vertex-only): with a confident tempo the body heave is locked to the
    -- beat (one cycle per beat, cosine peaks on the beat); otherwise a slow 2.2 Hz carrier. The
    -- amplitude follows the bass drive and the F8 "Suspension, %" slider. The value goes to the ASI
    -- in the deform_op payload, which adds it to the visual body vertices (outer panels and the
    -- static parts like glass/lights together) — no physics forces.
    local susp_mul = math.clamp((state.bass_susp_strength or 100) / 100, 0.25, 1.25)
    local wave = 0.0
    if shake_on and bass_shake.susp_amp > 0.005 and bass_shake.near > 0.001 and susp_mul > 0.0 and not UI.is_open(page) then
        if bass_shake.bpm_ok then
            wave = math.cos(TAU * bass_shake.bpm_phase)
        else
            wave = math.sin(bass_shake.susp_phase)
        end
        wave = wave * bass_shake.body_amp * bass_shake.near * susp_mul
    end
    local target_z = SUSP_TRAVEL * wave
    advance_susp(dt, target_z)

    -- Physics wake without force: activate the vehicle's physics instance so the game keeps
    -- running the deformation update (0x52A5E00) while the car is parked/empty. Only needed at
    -- low speed (a moving car is simulated anyway) and with bass playing in the car or on foot
    -- near it (near gate above). No force is applied, so bumps/collisions have nothing to add to
    -- and door latches are never stressed.
    if not shake_on then return end
    local clock_now = bass_shake.clock or 0.0
    if bass_shake.wake_blocked and clock_now < (bass_shake.wake_retry_at or 0.0) then return end
    if bass_shake.susp_amp <= 0.005 or bass_shake.near <= 0.001 then return end
    if not natives_ready() then return end
    if UI.is_open(page) then return end
    local veh = bass_shake.veh
    if veh == nil then return end
    local handle_valid = vise.native.handle_valid
    if type(handle_valid) ~= "function" then return end
    local ok_h, ok = pcall(handle_valid, veh)
    if not ok_h or not ok then return end
    local ok_ex, exists = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", veh)
    if not ok_ex or exists ~= true then return end
    local ok_spd, spd = pcall(vise.native.call, "ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
    if ok_spd and type(spd) == "number" and spd > 1.0 then return end
    local ok_w, res_w = pcall(vise.native.call, "PHYSICS::ACTIVATE_PHYSICS", "h->", veh)
    if not ok_w or res_w == false then
        -- Backoff instead of a permanent latch; never fall back to a force.
        bass_shake.wake_blocked = true
        bass_shake.wake_retry_at = clock_now + 2.0
        if not bass_shake.wake_fail_logged then
            bass_shake.wake_fail_logged = true
            if type(vise.log) == "function" then vise.log("vi_ultimate_radio: PHYSICS::ACTIVATE_PHYSICS failed; retry in 2 s (no force fallback)") end
        end
    else
        bass_shake.wake_blocked = false
        bass_shake.wake_fail_logged = false
        if not bass_shake.wake_logged then
            bass_shake.wake_logged = true
            if type(vise.log) == "function" then vise.log("vi_ultimate_radio: physics wake = PHYSICS::ACTIVATE_PHYSICS (no force, ret " .. type(res_w) .. ")") end
        end
    end
end

local function update_bass_shake(dt: number)
    bass_shake.clock += dt
    if UI.is_open(page) then
        bass_shake.target = 0
        bass_shake.punch_target = 0
        bass_shake.sub_target = 0
        bass_shake.kick_target = 0
        bass_shake.lowmid_target = 0
        bass_shake.click_target = 0
        bass_shake.beat_target = 0
        bass_shake.cur = 0
        bass_shake.punch = 0
        bass_shake.sub = 0
        bass_shake.kick = 0
        bass_shake.lowmid = 0
        bass_shake.click = 0
        bass_shake.beat = 0
        bass_shake.susp_amp = 0
        bass_shake.body_amp = 0
        bass_shake.cam_amp = 0
        -- Let the visual heave settle on its spring (update_deform keeps sending susp until zero).
        advance_susp(dt, 0.0)
        return
    end
    if bass_shake.clock - bass_shake.last_event > 0.75 then
        bass_shake.target = 0
        bass_shake.punch_target = 0
        bass_shake.sub_target = 0
        bass_shake.kick_target = 0
        bass_shake.lowmid_target = 0
        bass_shake.click_target = 0
        bass_shake.beat_target = 0
    end
    -- Smooth, beat-preserving envelopes: no instant steps from the 20 Hz event stream.
    local cur_rate = if bass_shake.target > bass_shake.cur then 12.0 else 8.0
    bass_shake.cur += (bass_shake.target - bass_shake.cur) * math.min(1, dt * cur_rate)
    if bass_shake.target <= 0.001 and bass_shake.cur < 0.004 then bass_shake.cur = 0.0 end
    local punch_rate = if bass_shake.punch_target > bass_shake.punch then 30.0 else 16.0
    bass_shake.punch += (bass_shake.punch_target - bass_shake.punch) * math.min(1, dt * punch_rate)
    if bass_shake.punch_target <= 0.001 and bass_shake.punch < 0.004 then bass_shake.punch = 0.0 end
    -- multi-band envelopes for the deformation: fast attack, quick release
    local sr = if bass_shake.sub_target > bass_shake.sub then 14.0 else 8.0
    bass_shake.sub += (bass_shake.sub_target - bass_shake.sub) * math.min(1, dt * sr)
    local kr = if bass_shake.kick_target > bass_shake.kick then 28.0 else 14.0
    bass_shake.kick += (bass_shake.kick_target - bass_shake.kick) * math.min(1, dt * kr)
    local mr = if bass_shake.lowmid_target > bass_shake.lowmid then 24.0 else 12.0
    bass_shake.lowmid += (bass_shake.lowmid_target - bass_shake.lowmid) * math.min(1, dt * mr)
    local cr = if bass_shake.click_target > bass_shake.click then 40.0 else 20.0
    bass_shake.click += (bass_shake.click_target - bass_shake.click) * math.min(1, dt * cr)
    local br = if bass_shake.beat_target > bass_shake.beat then 45.0 else 18.0
    bass_shake.beat += (bass_shake.beat_target - bass_shake.beat) * math.min(1, dt * br)
    -- Frequencies track the actual frame rate (VISE ticks once per game frame): never above Nyquist. The
    -- frame-rate estimate is smoothed slowly and the suspension uses its own phase accumulator + envelope, so its
    -- motion is steady instead of drifting between fast and slow.
    local fps = if dt > 0.001 then 1.0 / dt else bass_shake.fps_est
    bass_shake.fps_est += (fps - bass_shake.fps_est) * math.min(1, dt * 0.5)
    -- Frame generation (DLSS-G / FSR FG / XeSS FG, 2x..6x) interpolates linearly between the base
    -- frames: motion near the base Nyquist is reconstructed wrong (smeared or frozen), especially
    -- with a static camera. The FG profile keeps the frequencies tied to the base fps but far
    -- below it (0.09 / 0.05 / 0.075 fps): linear-interpolation error of a sine is (2*pi*f*dt)^2/8,
    -- about 2-5% here, and it does not depend on the multiplier (the base frame interval sets it).
    bass_shake.fg = state.frame_gen == true and state.bass_fg_fix ~= false
    if bass_shake.fg then
        bass_shake.f_shiver = math.clamp(bass_shake.fps_est * 0.075, 1.8, 6.0)
        bass_shake.f_buzz = math.clamp(bass_shake.fps_est * 0.05, 1.2, 4.0)
    else
        bass_shake.f_shiver = math.clamp(bass_shake.fps_est * 0.42, 11.0, 24.0)
        bass_shake.f_buzz = math.clamp(bass_shake.fps_est * 0.47, 12.0, 27.0)
    end
    bass_shake.f_susp = SUSP_CARRIER_HZ
    local dtc = math.min(dt, 0.05) -- clamp a lag spike so the carrier phase does not jump
    bass_shake.susp_phase = (bass_shake.susp_phase + TAU * bass_shake.f_susp * dtc) % TAU
    local susp_rate = if bass_shake.cur > bass_shake.susp_amp then SUSP_ATTACK else SUSP_RELEASE
    bass_shake.susp_amp += (bass_shake.cur - bass_shake.susp_amp) * math.min(1, dt * susp_rate)
    if bass_shake.cur <= 0.001 and bass_shake.susp_amp < 0.004 then bass_shake.susp_amp = 0.0 end
    -- BPM-synced suspension: one vertical heave cycle per beat. The analyzer's beat envelope is a
    -- decaying pulse fired by its beat clock; re-lock only on a real beat onset (a rising edge),
    -- never on a sustained high level, and nudge the phase only a little so the vertical force
    -- stays continuous (a hard reset on a stuck high beat value doubled the heave rate and flipped
    -- the force abruptly). The tempo itself is smoothed and held briefly when confidence dips;
    -- without a tempo the carrier falls back to the fixed 2.2 Hz suspension carrier above.
    local bpm_raw = bass_shake.bpm or 0
    local conf_n = bass_shake.conf or 0
    local bt = bass_shake.beat_target or 0.0
    if conf_n > 0.15 and bpm_raw > 95.0 and bpm_raw < 215.0 then
        local prev_s = bass_shake.bpm_smooth or 0.0
        if prev_s <= 0.0 then bass_shake.bpm_smooth = bpm_raw
        else bass_shake.bpm_smooth = prev_s + (bpm_raw - prev_s) * math.min(1, dt * 0.8) end
        bass_shake.bpm_hold = 0.0
    else
        bass_shake.bpm_hold = (bass_shake.bpm_hold or 0.0) + dt
        if bass_shake.bpm_hold > 1.5 then bass_shake.bpm_smooth = 0.0 end
    end
    local bpm_n = bass_shake.bpm_smooth or 0.0
    bass_shake.bpm_ok = bpm_n > 95.0 and bpm_n < 215.0
    if bass_shake.bpm_ok then
        local period = 60.0 / bpm_n
        local ph = bass_shake.bpm_phase + dtc / period
        if ph >= 1.0 then ph = ph - 1.0 end
        local onset = bt > 0.5 and bt > (bass_shake.prev_beat_target or 0.0) + 0.05
        local since = bass_shake.clock - (bass_shake.bpm_beat_at or -10)
        local err = if ph > 0.5 then ph - 1.0 else ph
        if onset and err > -0.3 and err < 0.3 and since > period * 0.5 then
            -- pull the phase gently toward the onset; syncopated hits far from the predicted beat
            -- (|err| >= 0.3) are ignored
            ph = ph - 0.2 * err
            if ph < 0.0 then ph = ph + 1.0 end
            bass_shake.bpm_beat_at = bass_shake.clock
        end
        bass_shake.bpm_phase = ph
        bass_shake.bpm_pulse = bass_shake.bpm_pulse * math.exp(-dt / 0.2)
    else
        -- keep bpm_phase instead of resetting it: switching between the tempo-locked and the
        -- fallback carrier must not jump the visual body heave (phase is only advanced when ok)
        bass_shake.bpm_pulse = bass_shake.bpm_pulse * math.exp(-dt / 0.08)
    end
    bass_shake.prev_beat_target = bt
    -- Kick/808 punch: one short dip + nod per rising edge, with a small cooldown.
    if bass_shake.punch > 0.22 and bass_shake.punch > bass_shake.punch_prev + 0.015 and bass_shake.clock >= bass_shake.punch_next then
        bass_shake.punch_phase = 0.0
        bass_shake.punch_gain = math.clamp(bass_shake.punch, 0.0, 1.0)
        bass_shake.punch_next = bass_shake.clock + 0.11
    end
    bass_shake.punch_prev = bass_shake.punch
    if bass_shake.punch_phase >= 0.0 then
        bass_shake.punch_phase += dt / PUNCH_TIME
        if bass_shake.punch_phase >= 1.0 then bass_shake.punch_phase = -1.0 end
    end
    if bass_shake.clock - (bass_shake.target_t or -10) >= 0.1 then
        bass_shake.target_t = bass_shake.clock
        update_shake_target()
    end
    -- Non-linear rattle: Poisson impulses, only when the smoothed bass is above RATTLE_START.
    local buzz = math.clamp((state.bass_shake_buzz or 60) / 100, 0, 1)
    if buzz > 0.0 and bass_shake.body_amp > RATTLE_START and bass_shake.rattle_frames <= 0 then
        local over = bass_shake.body_amp - RATTLE_START
        local rate = RATTLE_RATE * math.pow(over / (1.0 - RATTLE_START), 1.2) * buzz
        if math.random() < rate * dt then
            if bass_shake.fg then
                bass_shake.rattle_frames = math.max(1, math.floor(0.12 / math.max(dt, 0.001) + 0.5))
            else
                bass_shake.rattle_frames = if math.random() < 0.25 then 2 else 1
            end
            bass_shake.rattle_total = bass_shake.rattle_frames
            bass_shake.rattle_x = math.random() * 2.0 - 1.0
            bass_shake.rattle_y = math.random() * 2.0 - 1.0
            local z = math.random() * 2.0 - 1.0
            bass_shake.rattle_z = if math.abs(z) < 0.35 then (if z < 0.0 then -0.35 else 0.35) else z
        end
    end
    update_camera_shake(dt)
    update_body_shake(dt)
    -- No opening/closing of doors, glass or trunk: the visible body effect comes from deformation.
    local active = bass_shake.susp_amp > 0.005 and bass_shake.near > 0.001 and not UI.is_open(page)
    bass_shake.active = active
    bass_shake.vis_on = false
end

-- Car body deformation from bass: the deformation solver itself flexes cosmetic body panels only
-- (bonnet, boot, roof, doors, wings, bumpers). The ASI hooks the game's vehicle deformation
-- container (0x490AE0) and adds a bass-driven offset to the flagged panel vertices; the optional
-- visual suspension heave (deform_op `susp`) also shifts the remaining visual container parts
-- (glass, lights, grille, ...) by the same vertical offset so the whole body moves together. The
-- game's own dirty-mask / copy / upload path publishes it to the render mesh. When the bass stops, the car
-- changes or the feature is turned off, the offsets are removed and the body returns to its exact
-- original shape.
local BODY_PANEL_IDS: { [number]: boolean } = {
    [0x659da09b] = true, -- bonnet
    [0xb55e9119] = true, -- boot
    [0xbc96a7e5] = true, -- roof
    [0x6801c9cc] = true, -- door_dside_f
    [0xe179bcee] = true, -- door_dside_r
    [0x98303b0f] = true, -- door_pside_f
    [0x41628d75] = true, -- door_pside_r
    [0x1d4bd50d] = true, -- wing_lf
    [0xe89f6975] = true, -- wing_rf
    [0xd4c24393] = true, -- wing_lr
    [0xc696a560] = true, -- wing_rr
    [0xe7a4b1f5] = true, -- bumper_f
    [0x8d48fd33] = true, -- bumper_r
}

local deform_ctl = {
    veh = nil, active = false, excited = {}, last_send = -10, last_wake = -10, quiet_since = 0, dbg_t = -10,
    wake_n = 0, wake_t = -10, wake_last = nil,
}

local function deform_valid_veh(veh: any): boolean
    if veh == nil then return false end
    local hv = vise.native.handle_valid
    if type(hv) == "function" then
        local ok, okv = pcall(hv, veh)
        if not ok or not okv then return false end
    end
    local ok, ex = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", veh)
    return ok and ex == true
end

local function deform_signed_id(id: number): number
    return if id >= 2147483648 then id - 4294967296 else id
end

local BODY_PANEL_LIST = {
    0x659da09b, -- bonnet
    0xb55e9119, -- boot
    0xbc96a7e5, -- roof
    0x6801c9cc, -- door_dside_f
    0xe179bcee, -- door_dside_r
    0x98303b0f, -- door_pside_f
    0x41628d75, -- door_pside_r
    0x1d4bd50d, -- wing_lf
    0xe89f6975, -- wing_rf
    0xd4c24393, -- wing_lr
    0xc696a560, -- wing_rr
    0xe7a4b1f5, -- bumper_f
    0x8d48fd33, -- bumper_r
}

-- Valid state hashes from the game's vehicle damage-state table (0xA020CB0): JOAAT("setDamage").
-- 0x22/0x34 from the previous build were not keys in that table and were silently ignored.
local DEFORM_STATE_SET_DAMAGE = 0xC8F06746
-- Light dent per cosmetic panel (raw damage scale 0..1000; a crash left ~48 on the bonnet).
local DEFORM_PANEL_DAMAGE: { [number]: number } = {
    [0x659da09b] = 45.0, -- bonnet
    [0xb55e9119] = 35.0, -- boot
    [0xbc96a7e5] = 30.0, -- roof
    [0x6801c9cc] = 25.0, -- door_dside_f
    [0xe179bcee] = 25.0, -- door_dside_r
    [0x98303b0f] = 25.0, -- door_pside_f
    [0x41628d75] = 25.0, -- door_pside_r
    [0x1d4bd50d] = 25.0, -- wing_lf
    [0xe89f6975] = 25.0, -- wing_rf
    [0xd4c24393] = 25.0, -- wing_lr
    [0xc696a560] = 25.0, -- wing_rr
    [0xe7a4b1f5] = 30.0, -- bumper_f
    [0x8d48fd33] = 30.0, -- bumper_r
}

-- Bass-driven body flex: the ASI hooks the deformation solver (0x490AE0) and squashes the
-- container vertex array [container+0x140] in step with the bass envelope; the engine's own dirty
-- mask/copy/upload step then propagates it to the render copy (+0x150). No gate bytes, no m18/m28.
-- The container itself (fragment+0x118) is created lazily by the game only after a part-damage
-- event, so on activation we send one tiny 1.0 event to the bonnet (it does not register raw
-- damage) purely to make the container exist. When the bass stops (or the car changes / setting is
-- off) we send on=false and the hook removes its delta on the next update.
deform_reset = function()
    send({ cmd = "deform_op", on = false })
    deform_ctl.active = false
    deform_ctl.veh = nil
    deform_ctl.last_env = 0.0
    deform_ctl.susp_sent = false
    deform_ctl.invalid_since = nil
    -- the next activation re-sends the tiny wake event so a reused vehicle handle still gets its container
    deform_ctl.woke_veh = nil
    deform_ctl.wake_n = 0
    deform_ctl.wake_t = -10
    deform_ctl.wake_last = nil
    bass_shake.deform_armed = false
    bass_shake.deform_wake = nil
end

-- Standard cosmetic body panels (bonnet, boot, roof, door, bumper). The ASI tells us which one
-- exists on the current car (payload.wake); the rest are fallbacks in case the G15 list is not
-- readable yet when the first wake is sent.
local WAKE_PARTS = { 0x659da09b, 0xb55e9119, 0xbc96a7e5, 0xe179bcee, 0x8d48fd33, 0x6801c9cc, 0x98303b0f }

local function deform_init_wake(veh: any, sid: number, n: number)
    -- The ASI creates the game's deformation container itself through the engine's ensure-container
    -- function (no damage poke needed); this command only logs which panel the car has.
    send({ cmd = "deform_wake", part = tostring(sid), n = tostring(n) })
end

-- One wake attempt: the game creates its deformation container lazily on a part damage event, and
-- the hard-coded bonnet id does nothing on a car without a bonnet (or when the first call lands
-- before the car is ready). Try the panel the ASI found on this car first, then cycle the others.
local function deform_wake_attempt(veh: any)
    local n = deform_ctl.wake_n or 0
    local preferred = bass_shake.deform_wake
    local last = deform_ctl.wake_last
    local sid = nil
    if n == 0 and preferred ~= nil and preferred ~= 0 then
        sid = preferred
    else
        for k = 0, #WAKE_PARTS - 1 do
            local cand = deform_signed_id(WAKE_PARTS[((n + k) % #WAKE_PARTS) + 1])
            if cand ~= last then sid = cand; break end
        end
    end
    if sid == nil then sid = deform_signed_id(WAKE_PARTS[1]) end
    deform_ctl.wake_last = sid
    deform_ctl.wake_t = hair_ctl.clock
    deform_ctl.wake_n = n + 1
    deform_ctl.woke_veh = veh
    deform_init_wake(veh, sid, deform_ctl.wake_n)
end

local function update_deform(dt: number)
    if not state.bass_deform then
        if deform_ctl.active or deform_ctl.veh ~= nil then deform_reset() end
        return
    end
    local veh = bass_shake.veh
    -- Deformation follows the station while the player is in the car or near it on foot (drive is
    -- scaled by `near`, which fades with distance); a missing vehicle handle releases it (debounced
    -- so a transient miss during a vehicle switch does not release and re-arm the hook).
    if not deform_valid_veh(veh) then
        if deform_ctl.invalid_since == nil then deform_ctl.invalid_since = hair_ctl.clock end
        if hair_ctl.clock - deform_ctl.invalid_since >= 0.5 then
            if deform_ctl.active or deform_ctl.veh ~= nil then deform_reset() end
        end
        return
    end
    deform_ctl.invalid_since = nil
    if deform_ctl.veh ~= veh then
        if deform_ctl.active or deform_ctl.veh ~= nil then deform_reset() end
        deform_ctl.veh = veh
        deform_ctl.active = false
        deform_ctl.quiet_since = hair_ctl.clock
        deform_ctl.last_send = -10
        deform_ctl.dbg_t = -10
        deform_ctl.last_env = 0.0
    end
    local near = bass_shake.near or 0.0
    local sub = math.clamp((bass_shake.sub or 0) * near, 0.0, 1.0)
    local kick = math.clamp((bass_shake.kick or 0) * near, 0.0, 1.0)
    local click = math.clamp((bass_shake.click or 0) * near, 0.0, 1.0)
    local punch = math.clamp((bass_shake.punch or 0) * near, 0.0, 1.0)
    local beat = math.clamp((bass_shake.beat or 0) * (bass_shake.conf or 0) * near, 0.0, 1.0)
    if state.bass_shake == false then
        -- Global Bass shake switch off: no bass deformation and no container wake (only the
        -- visual heave's own decay is still sent below until it reaches zero).
        sub, kick, click, punch, beat = 0.0, 0.0, 0.0, 0.0, 0.0
    end
    local drive = math.max(sub, kick, punch, click, beat)
    local strength = math.clamp((state.bass_deform_strength or 75) / 100 * (0.55 + 0.45 * (state.bass_shake_strength or 85) / 100), 0, 1)
    local susp_now = bass_shake.susp_z or 0.0
    local susp_live = math.abs(susp_now) > 0.0005
    if drive > 0.03 then
        deform_ctl.quiet_since = hair_ctl.clock
        if not deform_ctl.active then
            deform_ctl.active = true
            deform_ctl.last_send = -10
            deform_ctl.wake_t = -10
            deform_ctl.wake_n = 0
            deform_ctl.wake_last = nil
        end
        -- Create the game's deformation container (one tiny damage event to an existing body panel).
        -- While the ASI reports the container is not armed yet, retry a few times with another panel:
        -- the first poke can be lost if the car is still initialising, and a car may have no bonnet.
        if bass_shake.deform_armed ~= true and (deform_ctl.wake_n or 0) < 4
            and hair_ctl.clock - (deform_ctl.wake_t or -10) >= 1.5 then
            deform_wake_attempt(veh)
        end
        deform_ctl.last_env = math.max(sub, kick)
    end
    -- Keep sending while the visual heave is still settling, and once more with susp=0 after it
    -- reaches zero, so the ASI never holds a stale nonzero susp_z until its 0.15 s timeout.
    local susp_send = deform_ctl.active == true and (susp_live or deform_ctl.susp_sent == true)
    if drive > 0.03 or susp_send then
        if deform_ctl.last_send < 0 or hair_ctl.clock - deform_ctl.last_send >= 0.02 then
            deform_ctl.last_send = hair_ctl.clock
            deform_ctl.susp_sent = susp_live
            local env = math.max(sub, kick)
            local susp_out = if susp_live then susp_now else 0.0
            -- Vehicle speed for the ASI door/panel watch log (to tell "doors drift while parked"
            -- from normal door animation when getting in/out).
            local spd = 0.0
            if type(vise.native) == "table" and type(vise.native.call) == "function" then
                local oks, sv = pcall(vise.native.call, "ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
                if oks and type(sv) == "number" then spd = sv end
            end
            send({ cmd = "deform_op", on = true, env = string.format("%.3f", env), sub = string.format("%.3f", sub),
                kick = string.format("%.3f", kick), click = string.format("%.3f", click), beat = string.format("%.3f", beat),
                punch = string.format("%.3f", punch), str = string.format("%.3f", strength),
                susp = string.format("%.4f", susp_out), spd = string.format("%.2f", spd) })
        end
    elseif deform_ctl.active and hair_ctl.clock - deform_ctl.quiet_since >= 5.0 then
        -- Short bass gaps are handled by the hook's own 0.15 s timeout (it decays and restores
        -- smoothly); only a long silence sends on=false, so brief dips no longer re-arm the hook.
        deform_reset()
    end
    if type(vise.log) == "function" and hair_ctl.clock - deform_ctl.dbg_t >= 2.0 then
        deform_ctl.dbg_t = hair_ctl.clock
        -- Diagnostic only (read-only native): physical door angles, to tell whether the doors
        -- swing on their own (game physics/state) or only the panel vertices move.
        local door_txt = ""
        if type(vise.native) == "table" and type(vise.native.call) == "function" then
            local angles: { string } = {}
            for idx = 0, 3 do
                local okr, ratio = pcall(vise.native.call, "VEHICLE::GET_VEHICLE_DOOR_ANGLE_RATIO", "h,i32->f32", veh, idx)
                angles[idx + 1] = if okr and type(ratio) == "number" then string.format("%.2f", ratio) else "?"
            end
            local oks, sv = pcall(vise.native.call, "ENTITY::GET_ENTITY_SPEED", "h->f32", veh)
            local spd = if oks and type(sv) == "number" then sv else 0.0
            door_txt = string.format(" spd=%.2f doors=%s", spd, table.concat(angles, ","))
        end
        vise.log(string.format("deform dbg: active=%s drive=%.2f env=%.2f%s", tostring(deform_ctl.active), drive, deform_ctl.last_env or 0.0, door_txt))
    end
end

local function update_hair(dt: number)
    hair_ctl.clock += dt
    if UI.is_open(page) then return end
    local eff, near, door_open, crouch = 0.0, 0.0, false, 1.0
    if state.hair_wind then
        eff, near, door_open, crouch = hair_effective_strength(dt)
    elseif hair_ctl.fluff <= 0.0001 then
        hair_ctl.eff, hair_ctl.near, hair_ctl.door_open, hair_ctl.crouch = 0.0, 0.0, false, 1.0
        reset_crouch_state()
        return
    end
    hair_ctl.eff, hair_ctl.near, hair_ctl.door_open, hair_ctl.crouch = eff, near, door_open, crouch
    if state.hair_wind and eff > 0.004 then
        if not hair_ctl.was_on or hair_ctl.clock - hair_ctl.last_send >= 0.08 then
            hair_send_state(eff, true)
            hair_ctl.last_send = hair_ctl.clock
        end
        hair_ctl.was_on = true
    elseif hair_ctl.was_on then
        send({ cmd = "hair", on = false })
        hair_ctl.was_on = false
    end
    local drive = math.clamp(bass_shake.cur * (0.75 + 0.55 * bass_shake.punch), 0.0, 1.0)
    hair_ctl.fluff = 0.0
    hair_ctl.applied = 0.0
    if state.hair_wind and hair_ctl.clock - hair_ctl.dbg_t >= 2.0 and type(vise.log) == "function" then
        hair_ctl.dbg_t = hair_ctl.clock
        vise.log(string.format("hair dbg: near=%.2f door_open=%s crouch=%s eff=%.3f bass=%.2f in_car=%s head_h=%.2f bone=%s mode=%s",
            near, tostring(door_open), tostring(crouch), eff, bass_shake.cur, tostring(bass_shake.in_car),
            hair_ctl.head_h or -1.0, tostring(hair_ctl.head_bone or -1), tostring(hair_ctl.ped_mode or -999)))
    end
end

local function update_debug_log()
    if not state.debug_log or UI.is_open(page) then return end
    if hair_ctl.clock - (hair_ctl.dbg2_t or -10) < 1.0 then return end
    hair_ctl.dbg2_t = hair_ctl.clock
    send({ cmd = "hair_dbg" })
    send({ cmd = "deform_dbg" })
    if type(vise.log) ~= "function" or type(vise) ~= "table" or type(vise.native) ~= "table" or type(vise.native.call) ~= "function" then return end
    local okp, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not okp or type(ped) ~= "string" then return end
    local okc, px, py, pz = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, false)
    local okv, vx, vy, vz = pcall(vise.native.call, "ENTITY::GET_ENTITY_VELOCITY", "h,i32->v3", ped, 0)
    local function b(native: string): boolean
        local ok, r = pcall(vise.native.call, native, "h->b", ped)
        return ok and r == true
    end
    local function num3(ok: boolean, x: any, y: any, z: any): (number, number, number)
        if ok and type(x) == "number" and type(y) == "number" and type(z) == "number" then return x, y, z end
        return 0.0, 0.0, 0.0
    end
    local cx, cy, cz = num3(okc, px, py, pz)
    local ux, uy, uz = num3(okv, vx, vy, vz)
    local fall, ff, jump = b("PED::IS_PED_FALLING"), b("PED::IS_PED_IN_PARACHUTE_FREE_FALL"), b("PED::IS_PED_JUMPING")
    local rag, foot = b("PED::IS_PED_RAGDOLL"), b("PED::IS_PED_ON_FOOT")
    local line = string.format("hair state: t=%.2f pos=(%.1f,%.1f,%.1f) vel=(%.1f,%.1f,%.1f) fall=%s ff=%s jump=%s rag=%s foot=%s in_car=%s near=%.2f eff=%.3f fluff=%.2f head=%.2f stand=%.2f crouch=%s",
        hair_ctl.clock, cx, cy, cz, ux, uy, uz,
        tostring(fall), tostring(ff), tostring(jump), tostring(rag), tostring(foot),
        tostring(bass_shake.in_car), hair_ctl.near or 0.0, hair_ctl.eff or 0.0, hair_ctl.fluff or 0.0,
        hair_ctl.head_h or -1.0, hair_ctl.stand_h or -1.0, tostring(hair_ctl.crouched == true))
    local key = string.format("%.1f,%.1f,%.1f,%.1f,%.1f,%.1f,%s%s%s%s%s%s,%.2f,%.2f,%.2f,%.2f,%.2f,%s",
        cx, cy, cz, ux, uy, uz, tostring(fall), tostring(ff), tostring(jump), tostring(rag), tostring(foot),
        tostring(bass_shake.in_car), hair_ctl.near or 0.0, hair_ctl.eff or 0.0, hair_ctl.fluff or 0.0,
        hair_ctl.head_h or -1.0, hair_ctl.stand_h or -1.0, tostring(hair_ctl.crouched == true))
    if key ~= hair_ctl.last_state_key then
        hair_ctl.last_state_key = key
        vise.log(line)
    end
end

local PERF = { t = 0.0, n = 0 }

vise.on_tick(function(dt: number)
    local k = key_down(state.hotkey)
    local p = pad_down(state.pad)
    if (k and not prev_key) or (p and not prev_pad) then
        toggle_menu()
    end
    prev_key, prev_pad = k, p
    update_bass_shake(dt)
    update_deform(dt)
    update_hair(dt)
    update_debug_log()
    if rebuild_pending and UI.is_open(page) and hair_ctl.clock >= rebuild_next then
        rebuild()
        rebuild_pending = false
        rebuild_next = hair_ctl.clock + 0.5
    end
    local open = UI.is_open(page)
    block_menu_input(open)
    menu_clock += dt
    if page ~= nil and page.tab ~= last_page_tab then
        last_page_tab = page.tab
        tab_switched_at = menu_clock
    end
    -- The game allows 400 script sprites per frame (shared by all scripts); the kit caps itself at
    -- 360. While our page is open it is the only thing on screen, so use the free headroom for the
    -- description text (otherwise long descriptions are cut off mid-sentence).
    if Draw.GAME ~= nil then
        local cap = if open then 392 else 360
        if Draw.GAME.max_per_frame ~= cap then Draw.GAME.max_per_frame = cap end
    end
    UI.tick(dt)
    PERF.t += dt
    PERF.n += 1
    if PERF.t >= 2.0 then
        if type(vise.log) == "function" then
            vise.log(string.format("perf: fps=%.1f dt=%.1fms deform=%s bass=%s menu=%s",
                PERF.n / PERF.t, 1000.0 * PERF.t / PERF.n,
                tostring(deform_ctl.active), tostring(bass_shake.active), tostring(open)))
        end
        PERF.t, PERF.n = 0.0, 0
    end
end)
