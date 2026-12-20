[← Touchscreen tour](../interface.md)

# Clock and weather {#weather}

Swipe right from readings to open the clock and outdoor summary. The page can show the current outdoor temperature, the daily range, weather conditions, UV and outdoor AQI when the selected provider supplies them.

**Compared with the stock firmware**

- The stock firmware takes weather only from Qingping's service. Local Air uses a provider you choose, a local JSON server, or no weather at all.

Local Air adds a choice of weather provider under **Location**. You can choose a city through the touchscreen, use a supported external service or disable outdoor weather. The chosen weather source is checked before applying changes. Different sources provide different forecast periods and metrics.

Touch the weather or outdoor AQI area to open its chart. Where forecast data is available, you can switch between the next 24 hours and up to 15 local days, scroll the forecast and return to the previously selected period after the AQI explanation. A current-conditions-only provider can still fill the summary, even without chart data.

<div class="screens">

[![Daily forecast with high and low temperatures.](/screens/cgs1-weather-days.png)](/screens/cgs1-weather-days.png)
*Daily forecast with high and low temperatures.*

[![Hourly outdoor air quality forecast.](/screens/cgs1-aqi-hours.png)](/screens/cgs1-aqi-hours.png)
*Hourly outdoor air quality forecast.*

</div>

The [selected weather service](../guide#weather) supplies outdoor conditions. The indoor sensor cards continue to use the CGS1’s own sensors.
