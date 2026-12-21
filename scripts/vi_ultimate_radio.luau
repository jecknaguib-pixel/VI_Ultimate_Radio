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
    bass_shake_threshold = 15,
    bass_shake_strength = 85,
    bass_shake_buzz = 70,
    bass_boost_db = 0,
    hair_wind = true,
    hair_bass = true,
    hair_mode = "swirl",
    hair_strength = 100,
    hair_swirl = 70,
    hair_updraft = 0,
    hair_wet = 100,
    bass_deform = true,
    bass_deform_strength = 80,
    debug_log = false,
    lang = "en",
    sources = {},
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
local SETTINGS_TAB = 2 -- tabs: 1 Menu, 2 Settings, 3 Bass, 4 Hair, 5 Help, 6 Sources
local BASS_TAB = 3
local HAIR_TAB = 4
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

local function now_line(): string
    if state.title == nil or state.title == "" then
        local label = if state.label ~= nil and state.label ~= "" then state.label else (if T ~= nil then T("no_source") else "no source")
        return label .. " (" .. (state.status or (if T ~= nil then T("idle") else "idle")) .. ")"
    end
    local artist = if state.artist ~= nil and state.artist ~= "" then " - " .. state.artist else ""
    return state.title .. artist
end

local function help_topic(label: string, body: string): any
    return UI.action(label, nil, { desc = body })
end

local sources_page_list: any = nil
local page: any = nil
local sources_list: any = nil
local settings_list: any = nil
local bass_list: any = nil
local hair_list: any = nil
local help_list: any = nil
local rebuild: () -> () = nil
local rebuild_pending = false
local rebuild_next = 0
local hair_reset_all: () -> () = nil
local deform_reset: () -> () = nil
-- Forward declaration: hair helpers below read bass_shake at runtime; the table is created later.
local bass_shake: any = nil
local menu_blocked = false
local menu_block_next = 0
-- Gameplay control actions (from ui_kit's verified list; never the GAME_MENU_*/SCRIPT_PAD_*/
-- FRONTEND_* actions the kit reads for navigation). DISABLE_CONTROL_ACTION's third argument must
-- be true to actually disable the action; ui_kit passes false (a no-op in 1.0.2.1).
local MENU_BLOCK_HASHES = {
    0x4CF871D0, 0x0F39B3D4, 0x972F8D1E, 0xE8342FF2, 0x580C4473, 0xF1301666, 0xAC4BD4F1,
    0xD9D0E1C0, 0x8FFC75D6, 0xCEFD9220, 0x07CE1E61, 0xF84FA74F, 0xB2F377E8, 0xE30CD707,
    0xDE794E3E, 0xDB096B85, 0x06052D11, 0x7DCA9C75, 0xB73BCA77, 0xF19BE385, 0x9469BE68,
    0xCEE12B50, 0xD0842EDF, 0xF78D7337, 0x7F8D09B8, 0x9959A6F0, 0xF8982F00, 0xF63A17F9,
    0x26A18F47, 0x09A92B8B, 0xF6BB7378, 0x424BD2D2, 0xFEFAB9B4, 0x63A0D258, 0x65D24C98,
    0x22E0F7E7, 0x9785CE13, 0x889A626F, 0x4D8FB4C1, 0xFDA83190,
}

local function set_player_controls(on: boolean): string
    if type(vise) ~= "table" or type(vise.native) ~= "table" or type(vise.native.call) ~= "function" then return "no native api" end
    local ok1 = pcall(vise.native.call, "PLAYER::SET_PLAYER_CONTROL", "i32,i32,i32->", 0, if on then 0 else 1, 0)
    local okc, ctrl = pcall(vise.native.call, "PLAYER::IS_PLAYER_CONTROL_ON", "i32->b", 0)
    return string.format("set_ctrl=%s ctrl_on=%s", tostring(ok1), tostring(okc and ctrl))
end

local function block_gameplay_controls()
    if type(vise) ~= "table" or type(vise.native) ~= "table" or type(vise.native.call) ~= "function" then return end
    for _, h in ipairs(MENU_BLOCK_HASHES) do
        pcall(vise.native.call, "PAD::DISABLE_CONTROL_ACTION", "i32,u32,b->", 0, h, true)
    end
end

-- ---------------------------------------------------------------------------------------------
-- Language (English / Русский) and localized menu rows
-- ---------------------------------------------------------------------------------------------
local LANG_LABELS = { en = "English", ru = "Русский" }

local TR: { [string]: { [string]: string } } = {
    en = {
        title = "VI Ultimate Radio",
        tab_menu = "Menu", tab_settings = "Settings", tab_bass = "Bass", tab_hair = "Hair", tab_help = "Help", tab_sources = "Sources",
        ui_default = "Default", ui_higher = "Higher", ui_lower = "Lower", ui_on = "On", ui_off = "Off",
        author = "Author", by = "by vzlslvt  -  0.4.0", config_file = "Config file", config_path = "plugins/vi_ultimate_radio.toml",
        not_selected = "not selected", not_running = "not running", auto_tag = "[auto]", car_tag = "[car]", foot_tag = "[on foot]",
        no_source = "no source", idle = "idle",
        menu_station = "Station", menu_source = "Source", menu_volume = "Volume", menu_now = "Now playing",
        menu_transport = "Transport", menu_play = "Play", menu_pause = "Pause", menu_next = "Next track", menu_prev = "Previous track",
        menu_play_d = "Resume playback in the selected player (same as its Play button).",
        menu_pause_d = "Pause playback in the selected player (same as its Pause button).",
        menu_next_d = "Skip to the next track. Hotkey: Ctrl+Right; gamepad: radio wheel + B.",
        menu_prev_d = "Go back to the previous track. Hotkey: Ctrl+Left; gamepad: radio wheel + X.",
        menu_choose_source = "Choose source...",
        menu_choose_source_d = "Open the Sources tab: desktop apps, browsers and local players.",
        menu_launch = "Launch / open app",
        menu_launch_d = "Launch or bring to front the selected player.",
        menu_settings_hdr = "Settings",
        menu_bass = "Bass settings...",
        menu_bass_d = "Shake, buzz, motion blur, bass boost and body deformation.",
        menu_hair = "Hair settings...",
        menu_hair_d = "Hair effect near the car.",
        menu_all = "All settings...",
        menu_all_d = "Hotkeys, volumes, language and diagnostics.",
        menu_language = "Language: %s",
        menu_language_d = "Switch the menu language between English and Русский. Applies immediately and is saved to the config.",
        src_current = "Current", src_auto = "Auto - follow active player",
        src_auto_d = "Automatically pick whichever player is currently playing.",
        src_use = "Use %s for this station.",
        group_desktop = "Desktop apps", group_browser = "Browsers (web players)", group_local = "Local players", group_custom = "Custom players",
        set_lang = "Language / Язык",
        set_lang_d = "Menu language.\nDefault: English.\nEnglish: English interface.\nРусский: русский интерфейс.\nApplies immediately and is saved to the config.",
        set_autostart = "Autostart player",
        set_autostart_d = "Start the selected player when the game starts.",
        set_autostart_on = "the selected player launches with the game.",
        set_autostart_off = "launch the player yourself.",
        set_pause = "Pause on game start",
        set_pause_d = "Pause a player that was already playing before the game started.",
        set_pause_on = "music pauses and plays only through the station.",
        set_pause_off = "it keeps playing outside the station until you tune in.",
        set_key = "Menu key",
        set_key_d = "Keyboard key that opens and closes this menu.\nDefault: F8.\nChoose any key from the list, or OFF to disable the keyboard shortcut.",
        set_pad = "Menu pad combo",
        set_pad_d = "Gamepad combo that opens and closes this menu.\nDefault: LB+DPAD_UP.\nChoose another combo, or OFF to disable the gamepad shortcut.",
        set_vol_hdr = "Station volume",
        set_vol_car = "Radio volume in a car, %",
        set_vol_car_d = "Volume of every radio station in your own car.",
        set_vol_car_up = "louder in the car.",
        set_vol_car_down = "quieter in the car; 0% mutes all radios in your car.",
        set_vol_foot = "On-foot volume (this station), %",
        set_vol_foot_d = "Volume of VI Ultimate Radio outside a car.",
        set_vol_foot_up = "louder on foot.",
        set_vol_foot_down = "quieter on foot; 0% mutes on foot.",
        set_bass_hdr = "Bass",
        set_bass = "Bass shake & boost",
        set_bass_d = "Open the Bass tab: shake, buzz, boost and body deformation.",
        set_diag_hdr = "Diagnostics",
        set_log = "Log debug data (hair/deform)",
        set_log_d = "Write diagnostic data to the logs (hair context, deform container, player state).",
        set_log_on = "detailed logs for troubleshooting.",
        set_log_off = "no diagnostic log spam.",
        bass_hdr_shake = "Bass shake",
        bass_shake = "Shake car from bass",
        bass_shake_d = "Shake the car body and camera from the bass of VI Ultimate Radio.",
        bass_shake_on = "the body and camera react to bass.",
        bass_shake_off = "no shake.",
        bass_thr = "Bass threshold, %",
        bass_thr_d = "Bass level needed before the shake starts.",
        bass_thr_up = "only louder bass triggers the shake (calmer, less sensitive).",
        bass_thr_down = "the shake starts at quieter bass (more sensitive).",
        bass_str = "Shake strength, %",
        bass_str_d = "How strongly full bass shakes the car and camera.",
        bass_str_up = "stronger shake at full bass.",
        bass_str_down = "weaker shake; 0% turns the shake off.",
        bass_buzz = "Fast buzz, %",
        bass_buzz_d = "Fast body/panel buzz layered on the shake.",
        bass_buzz_up = "stronger and more frequent buzz.",
        bass_buzz_down = "smoother shake; 0% disables the buzz.",
        bass_blur = "Motion blur",
        bass_blur_d = "Keep the game's motion blur allowed while the camera shakes.",
        bass_blur_on = "motion blur works during the shake.",
        bass_blur_off = "motion blur is suppressed during the shake.",
        bass_boost_hdr = "Bass boost",
        bass_boost = "Bass boost, dB",
        bass_boost_d = "Low-shelf bass boost with a limiter.",
        bass_boost_up = "more low end (+12 dB max).",
        bass_boost_down = "less boost; 0 dB = no boost.",
        bass_boost_keys = "Boost hotkeys", bass_boost_keys_v = "Ctrl+Shift+Up / Down",
        bass_deform_hdr = "Body deformation",
        bass_deform = "Deform body from bass",
        bass_deform_d = "Body panels flex from bass while the station plays from your car.",
        bass_deform_on = "roof, bonnet, boot and doors breathe with the bass; restored when the bass stops.",
        bass_deform_off = "the body is restored and stays rigid.",
        bass_deform_str = "Deform strength, %",
        bass_deform_str_d = "How strongly bass flexes the body panels.",
        bass_deform_str_up = "deeper panel flex (up to ~6 cm on beats at 100%).",
        bass_deform_str_down = "subtler flex; 0% turns deformation off.",
        hair_hdr = "Hair effect (experimental)",
        hair_wind = "Hair effect near the car",
        hair_wind_d = "Experimental hair effect near your car: in the car or within 1.5 m of its doors (fades to 5 m); open door = full, closed = 5x weaker, crouch = x2.",
        hair_wind_on = "hair reacts near the car with the bass.",
        hair_wind_off = "no hair effect.",
        hair_bass = "Bass reactive",
        hair_bass_d = "Scale the hair effect with the station's bass.",
        hair_bass_on = "strength follows the bass.",
        hair_bass_off = "steady strength while near the car.",
        hair_reset = "Reset hair effect",
        hair_reset_d = "Turn the hair effect off and restore the default hair settings.",
        hair_info_radius = "Radius", hair_info_radius_v = "Full <=1.5 m; fades to 5 m. Closed door 5x weaker. Crouch x2.",
        hair_info_tip = "Tip", hair_info_tip_v = "Long or wavy hair, no hat.",
        hair_info_how = "Status", hair_info_how_v = "Experimental: bass-driven hair motion near the car; still being tuned.",
        help_hdr_about = "About",
        help_about = "VI Ultimate Radio", help_about_b = "by vzlslvt, version 0.4.0. One station for every player on this PC.",
        help_hdr_sources = "Sources",
        help_browsers = "Browsers", help_browsers_b = "Pick the browser playing SoundCloud, YouTube Music, VK or any web player.",
        help_local = "Local players", help_local_b = "MP3 / FLAC players with Windows media controls (WMP, AIMP, foobar2000, VLC...).",
        help_auto = "Auto", help_auto_b = "Follows the active media session when you switch players often.",
        help_custom = "Custom player", help_custom_b = "Add custom_sources in vi_ultimate_radio.toml: id|Label|exe.exe|smtc-id.",
        help_hdr_controls = "Controls",
        help_menu = "Menu", help_menu_b = "Press %s or %s to open this menu.",
        help_skip = "Track skip", help_skip_b = "Ctrl+Right / Ctrl+Left, or radio wheel + B / X on a gamepad.",
        help_hdr_volume = "Volume",
        help_vol = "Station volume", help_vol_b = "Car level: all stations in your car. On foot: VI Ultimate Radio only.",
        help_volkeys = "Volume keys", help_volkeys_b = "Ctrl+Up / Ctrl+Down, or radio wheel + LT / RT on a gamepad.",
        help_hdr_bass = "Bass",
        help_bass = "Bass shake", help_bass_b = "Station bass rumbles the car body and camera. Tune in the Bass tab.",
        help_boost = "Bass boost", help_boost_b = "Low-shelf boost +0..+12 dB with limiter. Ctrl+Shift+Up / Down.",
        help_deform = "Body deformation", help_deform_b = "Panels flex from bass while the station plays from your car; restored when the bass stops. Strength: Bass tab.",
        help_hdr_hair = "Hair",
        help_hair = "Hair effect", help_hair_b = "Experimental. Near the car: full within 1.5 m of the doors, fades to 5 m; closed door 5x weaker; crouch x2.",
        help_hdr_defaults = "Defaults",
        help_defaults = "Default values",
        help_defaults_b = "Language: English. Radio volume: 100%. On-foot volume: 100%. Bass shake: On, threshold 15%, strength 85%, fast buzz 70%, motion blur On. Bass boost: 0 dB. Body deformation: On, strength 80%. Hair effect: On, bass reactive On. Menu key: F8. Pad: LB+DPAD_UP.",
    },
    ru = {
        title = "VI Ultimate Radio",
        tab_menu = "Меню", tab_settings = "Настройки", tab_bass = "Бас", tab_hair = "Волосы", tab_help = "Справка", tab_sources = "Источники",
        ui_default = "По умолчанию", ui_higher = "Больше", ui_lower = "Меньше", ui_on = "Вкл", ui_off = "Выкл",
        author = "Автор", by = "от vzlslvt  -  0.4.0", config_file = "Файл конфигурации", config_path = "plugins/vi_ultimate_radio.toml",
        not_selected = "не выбран", not_running = "не запущено", auto_tag = "[авто]", car_tag = "[в машине]", foot_tag = "[пешком]",
        no_source = "нет источника", idle = "ожидание",
        menu_station = "Станция", menu_source = "Источник", menu_volume = "Громкость", menu_now = "Сейчас играет",
        menu_transport = "Управление", menu_play = "Играть", menu_pause = "Пауза", menu_next = "Следующий трек", menu_prev = "Предыдущий трек",
        menu_play_d = "Продолжить воспроизведение в выбранном плеере (как кнопка «Играть»).",
        menu_pause_d = "Поставить воспроизведение в выбранном плеере на паузу (как кнопка «Пауза»).",
        menu_next_d = "Перейти к следующему треку. Горячая клавиша: Ctrl+Right; геймпад: радиоколесо + B.",
        menu_prev_d = "Вернуться к предыдущему треку. Горячая клавиша: Ctrl+Left; геймпад: радиоколесо + X.",
        menu_choose_source = "Выбрать источник...",
        menu_choose_source_d = "Открыть вкладку «Источники»: приложения, браузеры и локальные плееры.",
        menu_launch = "Запустить приложение",
        menu_launch_d = "Запустить выбранный плеер или развернуть его окно.",
        menu_settings_hdr = "Настройки",
        menu_bass = "Настройки баса...",
        menu_bass_d = "Тряска, дребезг, размытие, усиление баса и деформация кузова.",
        menu_hair = "Настройки волос...",
        menu_hair_d = "Эффект волос рядом с машиной.",
        menu_all = "Все настройки...",
        menu_all_d = "Горячие клавиши, громкость, язык и диагностика.",
        menu_language = "Язык: %s",
        menu_language_d = "Переключить язык меню между English и Русский. Применяется сразу и сохраняется в конфиг.",
        src_current = "Текущий", src_auto = "Авто — следовать активному плееру",
        src_auto_d = "Автоматически выбирать плеер, который сейчас играет.",
        src_use = "Использовать %s для этой станции.",
        group_desktop = "Приложения", group_browser = "Браузеры (веб-плееры)", group_local = "Локальные плееры", group_custom = "Свои плееры",
        set_lang = "Язык / Language",
        set_lang_d = "Язык меню.\nПо умолчанию: English.\nEnglish: английский интерфейс.\nРусский: русский интерфейс.\nПрименяется сразу и сохраняется в конфиг.",
        set_autostart = "Автозапуск плеера",
        set_autostart_d = "Запускать выбранный плеер при старте игры.",
        set_autostart_on = "выбранный плеер запускается вместе с игрой.",
        set_autostart_off = "плеер нужно запускать вручную.",
        set_pause = "Пауза при старте игры",
        set_pause_d = "Ставить на паузу плеер, который уже играл до запуска игры.",
        set_pause_on = "музыка встаёт на паузу и играет только через станцию.",
        set_pause_off = "плеер продолжает играть вне станции, пока ты не переключишься на неё.",
        set_key = "Клавиша меню",
        set_key_d = "Клавиша, которая открывает и закрывает это меню.\nПо умолчанию: F8.\nВыбери любую клавишу из списка или OFF, чтобы отключить сочетание.",
        set_pad = "Комбинация геймпада",
        set_pad_d = "Комбинация геймпада для открытия и закрытия меню.\nПо умолчанию: LB+DPAD_UP.\nВыбери другую комбинацию или OFF, чтобы отключить.",
        set_vol_hdr = "Громкость станции",
        set_vol_car = "Громкость радио в машине, %",
        set_vol_car_d = "Громкость всех радиостанций в твоей машине.",
        set_vol_car_up = "громче в машине.",
        set_vol_car_down = "тише в машине; 0% — все радио в машине выключены.",
        set_vol_foot = "Громкость пешком (эта станция), %",
        set_vol_foot_d = "Громкость VI Ultimate Radio вне машины.",
        set_vol_foot_up = "громче пешком.",
        set_vol_foot_down = "тише пешком; 0% — выключено пешком.",
        set_bass_hdr = "Бас",
        set_bass = "Тряска и усиление баса",
        set_bass_d = "Открыть вкладку «Бас»: тряска, дребезг, усиление и деформация кузова.",
        set_diag_hdr = "Диагностика",
        set_log = "Писать отладочные логи (волосы/деформация)",
        set_log_d = "Писать диагностику в логи (контекст волос, контейнер деформации, состояние игрока).",
        set_log_on = "подробные логи для отладки.",
        set_log_off = "без отладочных записей.",
        bass_hdr_shake = "Тряска от баса",
        bass_shake = "Трясти машину от баса",
        bass_shake_d = "Тряска кузова и камеры от баса VI Ultimate Radio.",
        bass_shake_on = "кузов и камера реагируют на бас.",
        bass_shake_off = "тряски нет.",
        bass_thr = "Порог баса, %",
        bass_thr_d = "Уровень баса, при котором начинается тряска.",
        bass_thr_up = "тряска начинается только от более громкого баса (спокойнее, менее чувствительно).",
        bass_thr_down = "тряска начинается уже от тихого баса (чувствительнее).",
        bass_str = "Сила тряски, %",
        bass_str_d = "Насколько сильно полный бас трясёт машину и камеру.",
        bass_str_up = "сильнее тряска на полном басе.",
        bass_str_down = "слабее тряска; 0% — тряска выключена.",
        bass_buzz = "Быстрый дребезг, %",
        bass_buzz_d = "Быстрый дребезг кузова и панелей поверх тряски.",
        bass_buzz_up = "дребезг сильнее и чаще.",
        bass_buzz_down = "тряска плавнее; 0% — дребезг выключен.",
        bass_blur = "Размытие движения",
        bass_blur_d = "Разрешать игровое размытие движения, пока камера трясётся.",
        bass_blur_on = "размытие движения работает во время тряски.",
        bass_blur_off = "размытие движения подавляется во время тряски.",
        bass_boost_hdr = "Усиление баса",
        bass_boost = "Усиление баса, дБ",
        bass_boost_d = "Низкочастотное усиление баса с лимитером.",
        bass_boost_up = "больше низа (максимум +12 дБ).",
        bass_boost_down = "меньше усиления; 0 дБ — без усиления.",
        bass_boost_keys = "Горячие клавиши усиления", bass_boost_keys_v = "Ctrl+Shift+Up / Down",
        bass_deform_hdr = "Деформация кузова",
        bass_deform = "Деформировать кузов от баса",
        bass_deform_d = "Панели кузова гнутся от баса, пока станция играет из твоей машины.",
        bass_deform_on = "крыша, капот, багажник и двери «дышат» от баса; при остановке баса форма возвращается.",
        bass_deform_off = "кузов возвращается в норму и остаётся жёстким.",
        bass_deform_str = "Сила деформации, %",
        bass_deform_str_d = "Насколько сильно бас гнёт панели кузова.",
        bass_deform_str_up = "глубже прогиб панелей (до ~6 см на битах при 100%).",
        bass_deform_str_down = "прогиб слабее; 0% — деформация выключена.",
        hair_hdr = "Эффект волос (экспериментально)",
        hair_wind = "Эффект волос у машины",
        hair_wind_d = "Экспериментальный эффект волос рядом с машиной: в машине или в 1.5 м от дверей (затухает до 5 м); открытая дверь — полный, закрытая — в 5 раз слабее, присед — x2.",
        hair_wind_on = "волосы реагируют у машины вместе с басом.",
        hair_wind_off = "эффекта волос нет.",
        hair_bass = "Реакция на бас",
        hair_bass_d = "Масштабировать эффект волос громкостью баса станции.",
        hair_bass_on = "сила следует за басом.",
        hair_bass_off = "постоянная сила, пока ты рядом с машиной.",
        hair_reset = "Сбросить эффект волос",
        hair_reset_d = "Выключить эффект волос и вернуть настройки волос по умолчанию.",
        hair_info_radius = "Радиус", hair_info_radius_v = "Полный <=1.5 м; затухает до 5 м. Закрытая дверь в 5 раз слабее. Присед x2.",
        hair_info_tip = "Совет", hair_info_tip_v = "Длинные или волнистые волосы, без шапки.",
        hair_info_how = "Статус", hair_info_how_v = "Экспериментально: движение волос от баса у машины; ещё настраивается.",
        help_hdr_about = "О моде",
        help_about = "VI Ultimate Radio", help_about_b = "от vzlslvt, версия 0.4.0. Одна станция для любого плеера на этом ПК.",
        help_hdr_sources = "Источники",
        help_browsers = "Браузеры", help_browsers_b = "Выбери браузер, в котором играет SoundCloud, YouTube Music, VK или любой веб-плеер.",
        help_local = "Локальные плееры", help_local_b = "Плееры MP3 / FLAC с медиа-кнопками Windows (WMP, AIMP, foobar2000, VLC...).",
        help_auto = "Авто", help_auto_b = "Следует за активным плеером, если ты часто их переключаешь.",
        help_custom = "Свой плеер", help_custom_b = "Добавь custom_sources в vi_ultimate_radio.toml: id|Название|exe.exe|smtc-id.",
        help_hdr_controls = "Управление",
        help_menu = "Меню", help_menu_b = "Нажми %s или %s, чтобы открыть это меню.",
        help_skip = "Переключение треков", help_skip_b = "Ctrl+Right / Ctrl+Left или радиоколесо + B / X на геймпаде.",
        help_hdr_volume = "Громкость",
        help_vol = "Громкость станции", help_vol_b = "В машине: все станции. Пешком: только VI Ultimate Radio.",
        help_volkeys = "Клавиши громкости", help_volkeys_b = "Ctrl+Up / Ctrl+Down или радиоколесо + LT / RT на геймпаде.",
        help_hdr_bass = "Бас",
        help_bass = "Тряска от баса", help_bass_b = "Бас станции трясёт кузов и камеру. Настраивается во вкладке «Бас».",
        help_boost = "Усиление баса", help_boost_b = "Низкочастотное усиление +0..+12 дБ с лимитером. Ctrl+Shift+Up / Down.",
        help_deform = "Деформация кузова", help_deform_b = "Панели гнутся от баса, пока станция играет из твоей машины; при остановке баса форма возвращается. Сила — во вкладке «Бас».",
        help_hdr_hair = "Волосы",
        help_hair = "Эффект волос", help_hair_b = "Экспериментально. У машины: полный в 1.5 м от дверей, затухает до 5 м; закрытая дверь в 5 раз слабее; присед x2.",
        help_hdr_defaults = "Значения по умолчанию",
        help_defaults = "Значения по умолчанию",
        help_defaults_b = "Язык: English. Громкость в машине: 100%. Громкость пешком: 100%. Тряска от баса: Вкл, порог 15%, сила 85%, быстрый дребезг 70%, размытие движения Вкл. Усиление баса: 0 дБ. Деформация кузова: Вкл, сила 80%. Эффект волос: Вкл, реакция на бас Вкл. Клавиша меню: F8. Геймпад: LB+DPAD_UP.",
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

local function tip_slider(desc: string, def: string, up: string, down: string): string
    return desc .. "\n" .. T("ui_default") .. ": " .. def .. "\n" .. T("ui_higher") .. ": " .. up .. "\n" .. T("ui_lower") .. ": " .. down
end

local function tip_toggle(desc: string, def_on: boolean, on_txt: string, off_txt: string): string
    return desc .. "\n" .. T("ui_default") .. ": " .. (if def_on then T("ui_on") else T("ui_off"))
        .. "\n" .. T("ui_on") .. ": " .. on_txt .. "\n" .. T("ui_off") .. ": " .. off_txt
end

local function apply_language()
    if page == nil then return end
    page.title = T("title")
    local names = { T("tab_menu"), T("tab_settings"), T("tab_bass"), T("tab_hair"), T("tab_help"), T("tab_sources") }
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
    table.insert(rows, UI.info(T("author"), T("by")))
    table.insert(rows, UI.info(state.station or "VI Ultimate Radio", state.status or T("idle")))
    table.insert(rows, UI.info(T("menu_source"), (state.label or T("not_selected")) .. (state.mode == "auto" and ("  " .. T("auto_tag")) or "")))
    table.insert(rows, UI.info(T("menu_volume"), tostring(state.volume or 100) .. "%" .. (state.in_car and ("  " .. T("car_tag")) or ("  " .. T("foot_tag")))))
    table.insert(rows, UI.action(T("menu_now"), nil, { desc = now_line() }))
    table.insert(rows, UI.header(T("menu_transport")))
    table.insert(rows, UI.action(T("menu_play"), function() send({ cmd = "play" }) end, { desc = T("menu_play_d") }))
    table.insert(rows, UI.action(T("menu_pause"), function() send({ cmd = "pause" }) end, { desc = T("menu_pause_d") }))
    table.insert(rows, UI.action(T("menu_next"), function() send({ cmd = "next" }) end, { desc = T("menu_next_d") }))
    table.insert(rows, UI.action(T("menu_prev"), function() send({ cmd = "prev" }) end, { desc = T("menu_prev_d") }))
    table.insert(rows, UI.header(T("menu_station")))
    table.insert(rows, UI.action(T("menu_choose_source"), function()
        if page ~= nil then page:set_tab(SOURCES_TAB) end
    end, { desc = T("menu_choose_source_d") }))
    table.insert(rows, UI.action(T("menu_launch"), function() send({ cmd = "launch", source = state.source }) end, { desc = T("menu_launch_d") }))
    table.insert(rows, UI.header(T("menu_settings_hdr")))
    table.insert(rows, UI.action(T("menu_bass"), function()
        if page ~= nil then page:set_tab(BASS_TAB) end
    end, { desc = T("menu_bass_d") }))
    table.insert(rows, UI.action(T("menu_hair"), function()
        if page ~= nil then page:set_tab(HAIR_TAB) end
    end, { desc = T("menu_hair_d") }))
    table.insert(rows, UI.action(T("menu_all"), function()
        if page ~= nil then page:set_tab(SETTINGS_TAB) end
    end, { desc = T("menu_all_d") }))
    local cur_lang = state.lang or "en"
    table.insert(rows, UI.action(T("menu_language", LANG_LABELS[cur_lang] or cur_lang), function()
        set_language(if cur_lang == "ru" then "en" else "ru")
    end, { desc = T("menu_language_d") }))
    return rows
end

local function build_sources_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info(T("src_current"), (state.label or T("not_selected")) .. (state.mode == "auto" and ("  " .. T("auto_tag")) or "")))
    table.insert(rows, UI.action(T("src_auto"), function()
        send({ cmd = "select", source = "auto" })
    end, { desc = T("src_auto_d") }))

    local groups = { "desktop", "browser", "local", "custom" }
    local by_group: { [string]: { any } } = { desktop = {}, browser = {}, ["local"] = {}, custom = {} }
    for _, s in ipairs(state.sources or {}) do
        local g = if by_group[s.group] ~= nil then s.group else "desktop"
        table.insert(by_group[g], s)
    end
    for _, g in ipairs(groups) do
        if #by_group[g] > 0 then
            table.insert(rows, UI.header(T("group_" .. g)))
            for _, s in ipairs(by_group[g]) do
                local mark = if s.current then "  *" else ""
                local status = if s.running then "" else ("  (" .. T("not_running") .. ")")
                table.insert(rows, UI.action(s.label .. mark .. status, function()
                    send({ cmd = "select", source = s.id })
                end, { desc = T("src_use", s.label) }))
            end
        end
    end
    return rows
end

local function build_settings_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info(T("author"), T("by")))
    table.insert(rows, UI.choice(T("set_lang"), { "English", "Русский" }, if (state.lang or "en") == "ru" then 2 else 1, function(_, idx)
        set_language(if idx == 2 then "ru" else "en")
    end, { desc = T("set_lang_d") }))
    table.insert(rows, UI.toggle(T("set_autostart"), state.autostart, function(v)
        send({ cmd = "set", key = "autostart", value = if v then "true" else "false" })
    end, { desc = tip_toggle(T("set_autostart_d"), true, T("set_autostart_on"), T("set_autostart_off")) }))
    table.insert(rows, UI.toggle(T("set_pause"), state.pause_on_start, function(v)
        send({ cmd = "set", key = "pause_on_start", value = if v then "true" else "false" })
    end, { desc = tip_toggle(T("set_pause_d"), true, T("set_pause_on"), T("set_pause_off")) }))
    table.insert(rows, UI.choice(T("set_key"), KEY_OPTIONS, find_option(KEY_OPTIONS, state.hotkey), function(text)
        send({ cmd = "set", key = "gui_hotkey", value = text })
    end, { desc = T("set_key_d") }))
    table.insert(rows, UI.choice(T("set_pad"), PAD_OPTIONS, find_option(PAD_OPTIONS, state.pad), function(text)
        send({ cmd = "set", key = "gui_pad", value = text })
    end, { desc = T("set_pad_d") }))
    table.insert(rows, UI.header(T("set_vol_hdr")))
    table.insert(rows, UI.slider(T("set_vol_car"), { min = 0, max = 100, step = 5, value = state.vol_car or 100, format = "%d",
        desc = tip_slider(T("set_vol_car_d"), "100%", T("set_vol_car_up"), T("set_vol_car_down")) }, function(v)
        send({ cmd = "volume", car = true, value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.slider(T("set_vol_foot"), { min = 0, max = 100, step = 5, value = state.vol_portable or 100, format = "%d",
        desc = tip_slider(T("set_vol_foot_d"), "100%", T("set_vol_foot_up"), T("set_vol_foot_down")) }, function(v)
        send({ cmd = "volume", car = false, value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.header(T("set_bass_hdr")))
    table.insert(rows, UI.action(T("set_bass"), function()
        if page ~= nil then page:set_tab(BASS_TAB) end
    end, { desc = T("set_bass_d") }))
    table.insert(rows, UI.header(T("set_diag_hdr")))
    table.insert(rows, UI.toggle(T("set_log"), state.debug_log, function(v)
        state.debug_log = v
    end, { desc = tip_toggle(T("set_log_d"), true, T("set_log_on"), T("set_log_off")) }))
    table.insert(rows, UI.info(T("config_file"), T("config_path")))
    return rows
end

local function build_bass_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info(T("author"), T("by")))
    table.insert(rows, UI.header(T("bass_hdr_shake")))
    table.insert(rows, UI.toggle(T("bass_shake"), state.bass_shake, function(v)
        send({ cmd = "set", key = "bass_shake", value = if v then "true" else "false" })
    end, { desc = tip_toggle(T("bass_shake_d"), true, T("bass_shake_on"), T("bass_shake_off")) }))
    table.insert(rows, UI.slider(T("bass_thr"), { min = 0, max = 100, step = 5, value = state.bass_shake_threshold or 15, format = "%d",
        desc = tip_slider(T("bass_thr_d"), "15%", T("bass_thr_up"), T("bass_thr_down")) }, function(v)
        send({ cmd = "set", key = "bass_shake_threshold", value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.slider(T("bass_str"), { min = 0, max = 100, step = 5, value = state.bass_shake_strength or 85, format = "%d",
        desc = tip_slider(T("bass_str_d"), "85%", T("bass_str_up"), T("bass_str_down")) }, function(v)
        send({ cmd = "set", key = "bass_shake_strength", value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.slider(T("bass_buzz"), { min = 0, max = 100, step = 5, value = state.bass_shake_buzz or 70, format = "%d",
        desc = tip_slider(T("bass_buzz_d"), "70%", T("bass_buzz_up"), T("bass_buzz_down")) }, function(v)
        send({ cmd = "set", key = "bass_shake_buzz", value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.toggle(T("bass_blur"), state.bass_motion_blur, function(v)
        send({ cmd = "set", key = "bass_motion_blur", value = if v then "true" else "false" })
    end, { desc = tip_toggle(T("bass_blur_d"), true, T("bass_blur_on"), T("bass_blur_off")) }))
    table.insert(rows, UI.header(T("bass_boost_hdr")))
    table.insert(rows, UI.slider(T("bass_boost"), { min = 0, max = 12, step = 1, value = state.bass_boost_db or 0, format = "+%d",
        desc = tip_slider(T("bass_boost_d"), "0 dB", T("bass_boost_up"), T("bass_boost_down")) }, function(v)
        send({ cmd = "set", key = "bass_boost_db", value = string.format("%.1f", v) })
    end))
    table.insert(rows, UI.info(T("bass_boost_keys"), T("bass_boost_keys_v")))
    table.insert(rows, UI.header(T("bass_deform_hdr")))
    table.insert(rows, UI.toggle(T("bass_deform"), state.bass_deform, function(v)
        state.bass_deform = v
        if not v and deform_reset ~= nil then deform_reset() end
    end, { desc = tip_toggle(T("bass_deform_d"), true, T("bass_deform_on"), T("bass_deform_off")) }))
    table.insert(rows, UI.slider(T("bass_deform_str"), { min = 0, max = 100, step = 5, value = state.bass_deform_strength or 80, format = "%d",
        desc = tip_slider(T("bass_deform_str_d"), "80%", T("bass_deform_str_up"), T("bass_deform_str_down")) }, function(v)
        state.bass_deform_strength = math.floor(v)
    end))
    table.insert(rows, UI.info(T("config_file"), T("config_path")))
    return rows
end

local function build_help_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.header(T("help_hdr_about")))
    table.insert(rows, help_topic(T("help_about"), T("help_about_b")))
    table.insert(rows, UI.header(T("help_hdr_sources")))
    table.insert(rows, help_topic(T("help_browsers"), T("help_browsers_b")))
    table.insert(rows, help_topic(T("help_local"), T("help_local_b")))
    table.insert(rows, help_topic(T("help_auto"), T("help_auto_b")))
    table.insert(rows, help_topic(T("help_custom"), T("help_custom_b")))
    table.insert(rows, UI.header(T("help_hdr_controls")))
    table.insert(rows, help_topic(T("help_menu"), T("help_menu_b", state.hotkey, state.pad)))
    table.insert(rows, help_topic(T("help_skip"), T("help_skip_b")))
    table.insert(rows, UI.header(T("help_hdr_volume")))
    table.insert(rows, help_topic(T("help_vol"), T("help_vol_b")))
    table.insert(rows, help_topic(T("help_volkeys"), T("help_volkeys_b")))
    table.insert(rows, UI.header(T("help_hdr_bass")))
    table.insert(rows, help_topic(T("help_bass"), T("help_bass_b")))
    table.insert(rows, help_topic(T("help_boost"), T("help_boost_b")))
    table.insert(rows, help_topic(T("help_deform"), T("help_deform_b")))
    table.insert(rows, UI.header(T("help_hdr_hair")))
    table.insert(rows, help_topic(T("help_hair"), T("help_hair_b")))
    table.insert(rows, UI.header(T("help_hdr_defaults")))
    table.insert(rows, help_topic(T("help_defaults"), T("help_defaults_b")))
    return rows
end

-- Hair wind (experimental). GTA VI hair is a GPU strand simulation (smh_sim_*); it reacts to the
-- real wind vector, wetness and head motion. The ASI (hair.rs) writes a scripted turbulent /
-- swirling / updraft vector into CWind so the Wind context and air drag/turbulence act on the
-- strands. Weather and hair wetness are optional layers.
local HAIR_MODE_KEYS = { "breeze", "gale", "swirl", "freefall", "storm" }
local HAIR_MODE_LABELS = { "Breeze", "Gale", "Swirl", "Freefall", "Storm" }
local HAIR_DOOR_FULL = 1.5          -- metres from the car doors: full hair effect
local HAIR_DOOR_ZERO = 5.0          -- metres from the car doors: effect fades out
local HAIR_DOOR_CLOSED = 0.2        -- closed door: 5x weaker (1/5)
local HAIR_FLUFF_DECAY_S = 60.0     -- seconds for the built-up fluff/wetness to fade to normal
-- Door handle points in vehicle local space (x right, y forward, z up): FL, FR, RL, RR.
local HAIR_DOOR_POINTS = {
    { -0.85, 0.25, 0.55 },
    { 0.85, 0.25, 0.55 },
    { -0.85, -0.75, 0.55 },
    { 0.85, -0.75, 0.55 },
}
local hair_ctl = {
    clock = 0, last_send = -10, last_wet = -10, wet_applied = 0.0, was_on = false,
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

local function hair_apply_wet(ped: string, wet: number)
    pcall(vise.native.call, "PED::_SET_PED_HAIR_WETNESS", "h,f32->", ped, wet)
end

local function build_hair_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info(T("author"), T("by")))
    table.insert(rows, UI.header(T("hair_hdr")))
    table.insert(rows, UI.toggle(T("hair_wind"), state.hair_wind, function(v)
        state.hair_wind = v
        hair_ctl.last_send = -10
        if not v then
            hair_ctl.was_on = false
            send({ cmd = "hair", on = false })
        end
    end, { desc = tip_toggle(T("hair_wind_d"), true, T("hair_wind_on"), T("hair_wind_off")) }))
    table.insert(rows, UI.toggle(T("hair_bass"), state.hair_bass, function(v)
        state.hair_bass = v
        hair_ctl.last_send = -10
    end, { desc = tip_toggle(T("hair_bass_d"), true, T("hair_bass_on"), T("hair_bass_off")) }))
    table.insert(rows, UI.action(T("hair_reset"), function()
        if hair_reset_all ~= nil then hair_reset_all() end
    end, { desc = T("hair_reset_d") }))
    table.insert(rows, UI.info(T("hair_info_radius"), T("hair_info_radius_v")))
    table.insert(rows, UI.info(T("hair_info_tip"), T("hair_info_tip_v")))
    table.insert(rows, UI.info(T("hair_info_how"), T("hair_info_how_v")))
    return rows
end

rebuild = function()
    if sources_list ~= nil then sources_list:set_rows(build_menu_rows()) end
    if settings_list ~= nil then settings_list:set_rows(build_settings_rows()) end
    if bass_list ~= nil then bass_list:set_rows(build_bass_rows()) end
    if hair_list ~= nil then hair_list:set_rows(build_hair_rows()) end
    if help_list ~= nil then help_list:set_rows(build_help_rows()) end
    if sources_page_list ~= nil then sources_page_list:set_rows(build_sources_rows()) end
end

hair_reset_all = function()
    state.hair_wind = true
    state.hair_bass = true
    state.hair_mode = "swirl"
    state.hair_strength = 100
    state.hair_swirl = 70
    state.hair_updraft = 0
    state.hair_wet = 100
    hair_ctl.last_send = -10
    hair_ctl.last_wet = -10
    hair_ctl.was_on = false
    hair_ctl.fluff = 0.0
    send({ cmd = "hair", on = false })
    rebuild()
end

local function apply_state(payload: any)
    if type(payload) ~= "table" then return end
    -- Fields shown as text in the Menu rows: when they change while F8 is open, the rows must be rebuilt,
    -- otherwise the open menu keeps showing the old source / track until it is closed and reopened.
    local old_source, old_label, old_mode = state.source, state.label, state.mode
    local old_station, old_title, old_artist, old_status = state.station, state.title, state.artist, state.status
    local old_in_car = state.in_car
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
    local bt = tonumber(payload.bass_shake_threshold)
    if bt ~= nil then state.bass_shake_threshold = math.floor(bt) end
    local bs = tonumber(payload.bass_shake_strength)
    if bs ~= nil then state.bass_shake_strength = math.floor(bs) end
    local bz = tonumber(payload.bass_shake_buzz)
    if bz ~= nil then state.bass_shake_buzz = math.floor(bz) end
    local bb = tonumber(payload.bass_boost_db)
    if bb ~= nil then state.bass_boost_db = math.floor(bb) end
    if type(payload.in_car) == "boolean" then state.in_car = payload.in_car end
    if type(payload.sources) == "table" then state.sources = payload.sources end
    local shown_changed = state.source ~= old_source or state.label ~= old_label or state.mode ~= old_mode
        or state.station ~= old_station or state.title ~= old_title or state.artist ~= old_artist
        or state.status ~= old_status or state.in_car ~= old_in_car
    if shown_changed then rebuild_pending = true end
end

page = UI.page({ title = "VI Ultimate Radio", tabs = {} })
sources_list = page:add_tab({ name = "Menu", rows = {} })
settings_list = page:add_tab({ name = "Settings", rows = {} })
bass_list = page:add_tab({ name = "Bass", rows = {} })
hair_list = page:add_tab({ name = "Hair", rows = {} })
help_list = page:add_tab({ name = "Help", rows = {} })
sources_page_list = page:add_tab({ name = "Sources", rows = {} })
apply_language()
rebuild()
rebuild_pending = false

-- The volume bar is shown while the radio wheel is open and fades in/out over 0.5 s. Volume changes outside the
-- wheel (Ctrl+Up/Down, F8 sliders) also show it briefly (1.5 s) as before; changes made while the wheel is open
-- rely on the wheel state so the bar hides as soon as the wheel closes.
local BAR_FADE = 0.5
local volume_bar = { value = 100, alpha = 0, show_until = -1, time = 0, wheel_open = false, suppress_until = -1 }

local function apply_volume_event(payload: any)
    if type(payload) ~= "table" then return end
    local v = tonumber(payload.volume)
    if v == nil then return end
    v = math.clamp(v, 0, 100)
    volume_bar.value = v
    if not volume_bar.wheel_open and volume_bar.time >= volume_bar.suppress_until then
        volume_bar.show_until = volume_bar.time + 1.5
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
    volume_bar.wheel_open = open
    volume_bar.show_until = -1
    if not open then volume_bar.suppress_until = volume_bar.time + 0.35 end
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

-- Bass shake (VI Ultimate Radio only, while the station is heard from the player's car):
--  * native (bass.rs) sends `amount` 0..1 (threshold/strength applied) and `punch` 0..1 (kick/808 hit envelope) ~20 Hz;
--  * the car body is the main carrier, and only in a pure vertical direction (a real subwoofer buzzes panels and
--    shakes the shell up/down very fast; it does not rock the car on its suspension like a lowrider):
--      - frame-rate-adaptive noise shiver (~fps/3, 8..14 Hz + a faster layer, always below Nyquist), vertical only;
--      - non-linear vertical rattle impulses (1-2 frames, Poisson up to ~11/s at full bass);
--      - short one-shot vertical punch dip on kick hits;
--    all forces are applied at the centre of mass (offset 0), so there is no pitch/roll torque at all;
--  * camera is only a secondary layer (small amplitude + fast flutter);
--  * after leaving the car the effect follows the remembered car while the player stays near it (the station
--    keeps playing from that car's radio, the same way the audio does).
local TAU = 6.283185307179586
local SHAKE_HASH = -2113511969      -- JOAAT32 0x82065DDF: default_third_person_recoil_shake (confirmed in VI data)
local CAM_BASE = 0.10               -- camera amplitude weight at the smoothed bass level (secondary layer)
local CAM_PUNCH = 0.08              -- extra camera amplitude weight on a kick/808 punch
local CAM_MAX = 0.14                -- hard amplitude cap (the body carries the effect)
local CAM_BUZZ_DEPTH = 0.50         -- fast camera amplitude flutter at Fast buzz 100%
local CAM_OUTSIDE = 0.35            -- camera share on foot near the car (times 1/(1+d/6) and distance fade)
local FORCE_EXTERNAL = 2
-- Body layers: APPLY_FORCE_TO_ENTITY with scaleByMass = true takes accelerations (m/s^2), applied at the centre
-- of mass so the body moves straight up/down (measured: 8 m/s^2 at 10 Hz ~ 3 cm peak-to-peak vertical travel).
-- Body: a single steady vertical sine carrier at the centre of mass (no pitch/roll torque). The amplitude follows
-- a slowly smoothed bass envelope, so the suspension travel does not jump between fast and slow.
local SUSP_ACCEL = 3.2              -- vertical acceleration amplitude at full bass, m/s^2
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
    cam_amp = 0, body_amp = 0, susp_amp = 0,
    clock = 0, last_event = -10,
    cam_started = false, cam_retry_at = 0,
    fps_est = 30, f_shiver = 11, f_buzz = 12, f_susp = 11.5, susp_phase = 0,
    punch_prev = 0, punch_phase = -1, punch_gain = 0, punch_next = 0,
    rattle_frames = 0, rattle_x = 0, rattle_y = 0, rattle_z = 0, rattle_signal = 0.0,
    vis_on = false, active = false,
    veh = nil, in_car = false, near = 0, cam_gate = 0, dist = 1e9,
    warned = false, body_warned = false,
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

if type(vise) == "table" and type(vise.events) == "table" and type(vise.events.on) == "function" then
    vise.events.on("viradio:state", apply_state)
    vise.events.on("viradio:volume", apply_volume_event)
    vise.events.on("viradio:wheel", apply_wheel_event)
    vise.events.on("viradio:bass", apply_bass_event)
end
if type(vise) == "table" and type(vise.on_unload) == "function" then
    vise.on_unload(function()
        send({ cmd = "vis", on = false })
        send({ cmd = "hair", on = false })
        if deform_reset ~= nil then deform_reset() end
        if hair_ctl.wet_applied > 0.001 and type(vise) == "table" and type(vise.native) == "table" and type(vise.native.call) == "function" then
            local okp, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
            if okp and type(ped) == "string" and ped ~= "" then hair_apply_wet(ped, 0.0) end
        end
        if menu_blocked then
            set_player_controls(true)
            menu_blocked = false
        end
        if bass_shake.cam_started and type(vise.native) == "table" and type(vise.native.call) == "function" then
            pcall(vise.native.call, "CAMERA::STOP_SCRIPT_GLOBAL_SHAKING", "b->", true)
        end
        bass_shake.cam_started = false
    end)
end
send({ cmd = "emit" })

-- Thin fully rounded volume bar under the radio track-name panel (no background plate).
UI.hud(function(dt: number)
    volume_bar.time += dt
    local target = if volume_bar.wheel_open or volume_bar.time <= volume_bar.show_until then 1 else 0
    local step = dt / BAR_FADE
    if volume_bar.alpha < target then
        volume_bar.alpha = math.min(target, volume_bar.alpha + step)
    elseif volume_bar.alpha > target then
        volume_bar.alpha = math.max(target, volume_bar.alpha - step)
    end
    if volume_bar.alpha <= 0.001 then return end
    local w, h = 300, 6
    local x, y = UI.anchor("top", w, h, 320)
    Draw.set_alpha(volume_bar.alpha)
    Draw.round_rect(x, y, w, h, h / 2, { 255, 255, 255, 0.22 })
    local fw = w * math.clamp(volume_bar.value / 100, 0, 1)
    if fw > 0 then
        Draw.round_rect(x, y, fw, h, math.min(h / 2, fw / 2), { 245, 245, 245, 0.95 })
    end
    Draw.set_alpha(1)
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
    -- Fast amplitude flutter on top of the smooth shake (secondary to the body effect).
    local flutter = 1.0 + CAM_BUZZ_DEPTH * buzz * noise1(bass_shake.clock * bass_shake.f_buzz + 7.7)
    if bass_shake.rattle_frames > 0 then
        flutter = flutter + 0.25 * buzz * bass_shake.rattle_z
    end
    local amp = math.clamp(bass_shake.cam_amp * flutter, 0.002, CAM_MAX)
    if active then
        if state.bass_motion_blur then
            -- Full motion blur allowed for this update; the camera motion supplies the actual motion.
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

local function update_body_shake(dt: number)
    local drive = math.clamp(bass_shake.cur * (0.75 + 0.55 * bass_shake.punch), 0.0, 1.0)
    bass_shake.body_amp += (drive - bass_shake.body_amp) * math.min(1, dt * 8.0)
    if drive <= 0.001 and bass_shake.body_amp < 0.004 then bass_shake.body_amp = 0.0 end
    bass_shake.rattle_signal = 0.0
    if bass_shake.rattle_frames > 0 then
        bass_shake.rattle_signal = bass_shake.rattle_z
        bass_shake.rattle_frames -= 1
    end
    if bass_shake.susp_amp <= 0.005 or bass_shake.near <= 0.001 then return end
    if not natives_ready() then return end
    -- The F8 page pauses the world behind it: do not feed forces into a frozen physics step.
    if UI.is_open(page) then return end
    local veh = bass_shake.veh
    if veh == nil then return end
    local handle_valid = vise.native.handle_valid
    if type(handle_valid) ~= "function" then return end
    local ok_h, ok = pcall(handle_valid, veh)
    if not ok_h or not ok then return end
    local ok_ex, exists = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", veh)
    if not ok_ex or exists ~= true then return end

    -- One steady vertical sine carrier; the slowly smoothed envelope keeps the travel stable (no fast/slow jumps).
    local fz = SUSP_ACCEL * bass_shake.susp_amp * bass_shake.near * math.sin(bass_shake.susp_phase)
    if math.abs(fz) > 0.0005 then
        -- Offset is exactly 0: no pitch/roll torque, the body only moves straight up and down.
        local ok_force = pcall(vise.native.call, "ENTITY::APPLY_FORCE_TO_ENTITY", "h,i32,v3,v3,i32,b,b,b,b,b->",
            veh, FORCE_EXTERNAL, 0.0, 0.0, fz, 0.0, 0.0, 0.0, 0, true, true, true, false, true)
        if not ok_force and not bass_shake.body_warned then
            bass_shake.body_warned = true
            if type(vise.log) == "function" then vise.log("vi_ultimate_radio: APPLY_FORCE_TO_ENTITY failed") end
        end
    end
end

local function update_bass_shake(dt: number)
    bass_shake.clock += dt
    if UI.is_open(page) then
        bass_shake.target = 0
        bass_shake.punch_target = 0
        bass_shake.cur = 0
        bass_shake.punch = 0
        bass_shake.susp_amp = 0
        bass_shake.body_amp = 0
        bass_shake.cam_amp = 0
        return
    end
    if bass_shake.clock - bass_shake.last_event > 0.35 then
        bass_shake.target = 0
        bass_shake.punch_target = 0
    end
    -- Smooth, beat-preserving envelopes: no instant steps from the 20 Hz event stream.
    local cur_rate = if bass_shake.target > bass_shake.cur then 5.5 else 2.8
    bass_shake.cur += (bass_shake.target - bass_shake.cur) * math.min(1, dt * cur_rate)
    if bass_shake.target <= 0.001 and bass_shake.cur < 0.004 then bass_shake.cur = 0.0 end
    local punch_rate = if bass_shake.punch_target > bass_shake.punch then 14.0 else 6.0
    bass_shake.punch += (bass_shake.punch_target - bass_shake.punch) * math.min(1, dt * punch_rate)
    if bass_shake.punch_target <= 0.001 and bass_shake.punch < 0.004 then bass_shake.punch = 0.0 end
    -- Frequencies track the actual frame rate (VISE ticks once per game frame): never above Nyquist. The
    -- frame-rate estimate is smoothed slowly and the suspension uses its own phase accumulator + envelope, so its
    -- motion is steady instead of drifting between fast and slow.
    local fps = if dt > 0.001 then 1.0 / dt else bass_shake.fps_est
    bass_shake.fps_est += (fps - bass_shake.fps_est) * math.min(1, dt * 0.5)
    bass_shake.f_shiver = math.clamp(bass_shake.fps_est * 0.42, 11.0, 24.0)
    bass_shake.f_buzz = math.clamp(bass_shake.fps_est * 0.47, 12.0, 27.0)
    bass_shake.f_susp = math.clamp(bass_shake.fps_est * 0.40, 10.5, 24.0)
    bass_shake.susp_phase = (bass_shake.susp_phase + TAU * bass_shake.f_susp * dt) % TAU
    local susp_rate = if bass_shake.cur > bass_shake.susp_amp then SUSP_ATTACK else SUSP_RELEASE
    bass_shake.susp_amp += (bass_shake.cur - bass_shake.susp_amp) * math.min(1, dt * susp_rate)
    if bass_shake.cur <= 0.001 and bass_shake.susp_amp < 0.004 then bass_shake.susp_amp = 0.0 end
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
            bass_shake.rattle_frames = if math.random() < 0.25 then 2 else 1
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

-- Car body deformation from bass: tiny real dents on pristine cosmetic body panels only
-- (bonnet, boot, roof, doors, wings, bumpers вЂ” never engine/mechanical parts or glass), then the
-- ASI pulses the game's deformScale (0x57272B0) with the bass envelope so the panels visibly flex.
-- When the bass stops / the car changes / the feature is turned off, the touched panels are
-- repaired with VEHICLE::_REPAIR_VEHICLE_PART and the scale is restored.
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
    deform_ctl.wake_n = 0
end

local function deform_init_wake(veh: any)
    local sid = deform_signed_id(0x659da09b) -- bonnet
    pcall(vise.native.call, "VEHICLE::_SET_VEHICLE_PART_DAMAGE", "h,i32,f32,b,b,h,i32->", veh, sid, 1.0, false, false, veh, 0)
end

local function update_deform(dt: number)
    if not state.bass_deform then
        if deform_ctl.active or deform_ctl.veh ~= nil then deform_reset() end
        return
    end
    local veh = bass_shake.veh
    if not deform_valid_veh(veh) then
        if deform_ctl.active or deform_ctl.veh ~= nil then deform_reset() end
        return
    end
    if deform_ctl.veh ~= veh then
        if deform_ctl.active or deform_ctl.veh ~= nil then deform_reset() end
        deform_ctl.veh = veh
        deform_ctl.active = false
        deform_ctl.quiet_since = hair_ctl.clock
        deform_ctl.last_send = -10
        deform_ctl.dbg_t = -10
        deform_ctl.last_env = 0.0
        deform_ctl.wake_n = 0
    end
    local drive = math.clamp(bass_shake.cur * bass_shake.near, 0.0, 1.0)
    local strength = math.clamp((state.bass_deform_strength or 80) / 100, 0, 1)
    if drive > 0.02 then
        deform_ctl.quiet_since = hair_ctl.clock
        if not deform_ctl.active then
            deform_ctl.active = true
            deform_ctl.last_send = -10
            deform_ctl.wake_n = 1
            deform_ctl.wake_t = hair_ctl.clock
            deform_init_wake(veh)
        elseif (deform_ctl.wake_n or 0) < 2 and hair_ctl.clock - (deform_ctl.wake_t or 0) >= 0.6 then
            deform_ctl.wake_n = (deform_ctl.wake_n or 0) + 1
            deform_ctl.wake_t = hair_ctl.clock
            deform_init_wake(veh)
        end
        local buzz = 0.5 + 0.5 * math.sin(bass_shake.susp_phase * 2.0 + 0.7)
        local env = math.clamp(drive * (0.85 + 0.15 * buzz), 0.0, 1.0)
        deform_ctl.last_env = env
        if deform_ctl.last_send < 0 or hair_ctl.clock - deform_ctl.last_send >= 0.05 then
            deform_ctl.last_send = hair_ctl.clock
            send({ cmd = "deform_op", on = true, env = string.format("%.3f", env), str = string.format("%.3f", strength) })
        end
    elseif deform_ctl.active and hair_ctl.clock - deform_ctl.quiet_since >= 2.0 then
        deform_reset()
    end
    if type(vise.log) == "function" and hair_ctl.clock - deform_ctl.dbg_t >= 2.0 then
        deform_ctl.dbg_t = hair_ctl.clock
        vise.log(string.format("deform dbg: active=%s drive=%.2f env=%.2f wake=%d", tostring(deform_ctl.active), drive, deform_ctl.last_env or 0.0, deform_ctl.wake_n or 0))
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
    -- VEHICLE/PED wetness (PED::_SET_PED_HAIR_WETNESS) turned out to be ped sweat/wetness that
    -- also marks the clothes, not hair fluff. The hair effect no longer uses it; clear any value
    -- left over from an earlier build once.
    local drive = math.clamp(bass_shake.cur * (0.75 + 0.55 * bass_shake.punch), 0.0, 1.0)
    hair_ctl.fluff = 0.0
    hair_ctl.applied = 0.0
    if state.hair_wind and hair_ctl.clock - hair_ctl.dbg_t >= 2.0 and type(vise.log) == "function" then
        hair_ctl.dbg_t = hair_ctl.clock
        vise.log(string.format("hair dbg: near=%.2f door_open=%s crouch=%s eff=%.3f bass=%.2f in_car=%s head_h=%.2f bone=%s mode=%s",
            near, tostring(door_open), tostring(crouch), eff, bass_shake.cur, tostring(bass_shake.in_car),
            hair_ctl.head_h or -1.0, tostring(hair_ctl.head_bone or -1), tostring(hair_ctl.ped_mode or -999)))
    end
    if hair_ctl.wet_applied > 0.001 and type(vise) == "table" and type(vise.native) == "table" and type(vise.native.call) == "function" then
        local okn, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
        local valid = okn and type(ped) == "string" and ped ~= ""
        if valid and type(vise.native.handle_valid) == "function" then
            local okv, hv = pcall(vise.native.handle_valid, ped)
            valid = okv and hv == true
        end
        if valid then
            hair_apply_wet(ped, 0.0)
            hair_ctl.wet_applied = 0.0
        end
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
    UI.tick(dt)
    -- While the F8 page is open the game must not receive gameplay input. Only gameplay control
    -- hashes are disabled (never the menu families ui_kit reads), and player control is switched
    -- off once on open / on once on close instead of every frame.
    local open = UI.is_open(page)
    if open then
        if not menu_blocked then
            local info = set_player_controls(false)
            menu_blocked = true
            if type(vise.log) == "function" then vise.log("menu: game controls blocked (" .. info .. ")") end
        end
        block_gameplay_controls()
    elseif menu_blocked then
        local info = set_player_controls(true)
        menu_blocked = false
        if type(vise.log) == "function" then vise.log("menu: game controls restored (" .. info .. ")") end
    end
end)
