import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';

class Day0WeatherService extends ChangeNotifier {
  static const String _xiaomiHost = 'weatherapi.market.xiaomi.com';
  static const Duration _cacheTtl = Duration(minutes: 30);
  static const Duration _connectTimeout = Duration(seconds: 5);
  static const Duration _requestTimeout = Duration(seconds: 6);
  static const int _maxBodyBytes = 1024 * 1024;

  Map<String, DailyWeather> _forecastByDate = const {};
  bool _loading = false;
  String? _error;
  bool _searchingCities = false;
  List<WeatherCity> _cityResults = const [];
  String? _citySearchError;

  String? _cacheKey;
  DateTime? _lastFetchedAt;
  int _forecastGen = 0;
  int _searchGen = 0;
  bool _disposed = false;

  Map<String, DailyWeather> get forecastByDate => _forecastByDate;
  bool get loading => _loading;
  String? get error => _error;
  bool get searchingCities => _searchingCities;
  List<WeatherCity> get cityResults => _cityResults;
  String? get citySearchError => _citySearchError;

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  void _safeNotify() {
    if (!_disposed) {
      notifyListeners();
    }
  }

  String _localeFor(AppLang lang) => lang == AppLang.ja ? 'ja_JP' : 'zh_CN';

  Future<void> refreshForecast(
    Day0Controller controller, {
    bool force = false,
  }) async {
    final prefs = controller.prefs;
    if (!prefs.weatherEnabled) {
      clearForecast();
      return;
    }

    final bridge = controller.bridge;
    final locationKey = prefs.weatherLocationKey.trim();
    if (bridge == null || locationKey.isEmpty) {
      clearForecast();
      return;
    }

    final today = dateOnly(controller.today);
    final reqTodayIso = formatIsoDate(today);
    final reqKey = locationKey;
    final reqLang = prefs.lang;
    final cacheKey = '$reqKey|${reqLang.toJson()}|$reqTodayIso';

    if (!force &&
        _cacheKey == cacheKey &&
        _lastFetchedAt != null &&
        DateTime.now().difference(_lastFetchedAt!) < _cacheTtl &&
        _forecastByDate.isNotEmpty) {
      return;
    }

    final gen = ++_forecastGen;
    _loading = true;
    _error = null;
    _safeNotify();

    final lat = prefs.weatherLat.trim().isEmpty ? '0' : prefs.weatherLat.trim();
    final lon = prefs.weatherLon.trim().isEmpty ? '0' : prefs.weatherLon.trim();
    final isGlobal = !reqKey.startsWith('weathercn:');
    final uri = Uri.https(_xiaomiHost, '/wtr-v3/weather/all', {
      'latitude': lat,
      'longitude': lon,
      'locationKey': reqKey,
      'days': '7',
      'appKey': 'weather20151024',
      'sign': 'zUFJoAR2ZVrDy1vF3D07',
      'isGlobal': isGlobal ? 'true' : 'false',
      'locale': _localeFor(reqLang),
    });

    try {
      final body = await _httpGetUtf8(uri);
      if (_disposed || gen != _forecastGen) {
        return;
      }
      final curPrefs = controller.prefs;
      if (!curPrefs.weatherEnabled ||
          curPrefs.weatherLocationKey.trim() != reqKey ||
          curPrefs.lang != reqLang ||
          formatIsoDate(dateOnly(controller.today)) != reqTodayIso) {
        _loading = false;
        _safeNotify();
        return;
      }

      final parsed = bridge.weatherParseForecast(raw: body, today: today);
      final maxDay = DateTime(today.year, today.month, today.day + 6);
      final filtered = <String, DailyWeather>{};
      for (final day in parsed) {
        final d = dateOnly(day.date);
        if (!d.isBefore(today) && !d.isAfter(maxDay)) {
          filtered[formatIsoDate(d)] = day;
        }
      }

      _forecastByDate = Map<String, DailyWeather>.unmodifiable(filtered);
      _cacheKey = cacheKey;
      _lastFetchedAt = DateTime.now();
      _loading = false;
      _error = null;
      _safeNotify();
    } catch (e) {
      if (_disposed || gen != _forecastGen) return;
      _loading = false;
      final curPrefs = controller.prefs;
      if (curPrefs.weatherEnabled &&
          curPrefs.weatherLocationKey.trim() == reqKey &&
          curPrefs.lang == reqLang &&
          formatIsoDate(dateOnly(controller.today)) == reqTodayIso) {
        _error = _formatError(e, reqLang);
      }
      _safeNotify();
    }
  }

  Future<List<WeatherCity>> searchCities(
    Day0Controller controller,
    String query,
  ) async {
    final q = query.trim();
    if (q.isEmpty) {
      clearCityResults();
      return const [];
    }

    final bridge = controller.bridge;
    if (bridge == null) {
      return const [];
    }

    final lang = controller.prefs.lang;
    final gen = ++_searchGen;
    _searchingCities = true;
    _citySearchError = null;
    _safeNotify();

    final uri = Uri.https(_xiaomiHost, '/wtr-v3/location/city/search', {
      'name': q,
      'locale': _localeFor(lang),
    });

    try {
      final body = await _httpGetUtf8(uri);
      if (_disposed || gen != _searchGen) {
        return const [];
      }

      final cities = bridge.weatherParseCities(body);
      _cityResults = List<WeatherCity>.unmodifiable(cities);
      _searchingCities = false;
      _citySearchError = null;
      _safeNotify();
      return _cityResults;
    } catch (e) {
      if (_disposed || gen != _searchGen) {
        return const [];
      }
      _searchingCities = false;
      _citySearchError = _formatError(e, lang);
      _safeNotify();
      return const [];
    }
  }

  void clearCityResults() {
    ++_searchGen;
    final changed =
        _cityResults.isNotEmpty || _citySearchError != null || _searchingCities;
    _cityResults = const [];
    _citySearchError = null;
    _searchingCities = false;
    if (changed) {
      _safeNotify();
    }
  }

  void clearForecast() {
    ++_forecastGen;
    final changed =
        _forecastByDate.isNotEmpty ||
        _loading ||
        _error != null ||
        _cacheKey != null ||
        _lastFetchedAt != null;
    _forecastByDate = const {};
    _loading = false;
    _error = null;
    _cacheKey = null;
    _lastFetchedAt = null;
    if (changed) {
      _safeNotify();
    }
  }

  Future<String> _httpGetUtf8(Uri uri) async {
    final client = HttpClient()..connectionTimeout = _connectTimeout;
    try {
      return await () async {
        final req = await client.getUrl(uri);
        req.followRedirects = false;
        req.headers.set(HttpHeaders.userAgentHeader, 'Day0-Mobile/1.0');
        req.headers.set(HttpHeaders.acceptHeader, 'application/json');
        req.headers.set(HttpHeaders.connectionHeader, 'close');
        final resp = await req.close();
        if (resp.statusCode < 200 || resp.statusCode >= 300) {
          throw HttpException('HTTP ${resp.statusCode}', uri: uri);
        }
        return _readResponseUtf8(resp, maxBytes: _maxBodyBytes);
      }().timeout(_requestTimeout);
    } finally {
      client.close(force: true);
    }
  }

  Future<String> _readResponseUtf8(
    HttpClientResponse resp, {
    required int maxBytes,
  }) async {
    final chunks = <List<int>>[];
    var total = 0;
    await for (final chunk in resp) {
      total += chunk.length;
      if (total > maxBytes) {
        throw const FormatException('Weather response exceeds 1 MB limit');
      }
      chunks.add(chunk);
    }
    if (chunks.isEmpty) return '';
    if (chunks.length == 1) return utf8.decode(chunks.first);
    final merged = List<int>.filled(total, 0);
    var offset = 0;
    for (final chunk in chunks) {
      merged.setRange(offset, offset + chunk.length, chunk);
      offset += chunk.length;
    }
    return utf8.decode(merged);
  }

  String _formatError(Object err, AppLang lang) {
    if (err is TimeoutException) {
      return lang == AppLang.ja ? '天気の取得がタイムアウトしました' : '获取天气超时，请稍后重试';
    }
    if (err is SocketException || err is HandshakeException) {
      return lang == AppLang.ja ? '天気サービスに接続できません' : '无法连接到天气服务，请检查网络';
    }
    if (err is HttpException) {
      return lang == AppLang.ja
          ? '天気の取得に失敗しました (${err.message})'
          : '获取天气失败 (${err.message})';
    }
    return lang == AppLang.ja ? '天気データの解析に失敗しました' : '解析天气数据失败';
  }
}
