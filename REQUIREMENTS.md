# Hardware requirements

* The software SHALL support compiling to a format to be executed by a Super Mini ESP32-C6 development board with 512KB Ram memory.
* The software SHALL support displaying content on a Waveshare 2.13 Inch e-Paper Display HAT 250x122 Resolution.

# Initialization

* WHEN the device is powered on, it should enter an initialization mode.
* WHEN the device is initializing, it SHALL continuously attempt to connect to the configured Wifi until successful or powered off.
* WHILE connecting to Wifi during initialization, the device shall display the message "Connection attempt {connection attempt number starting at 1} to \n {essid}".
* WHEN a Wifi connection attempt fails during initialization, the device shall wait 30 seconds and try again.
* WHEN a Wifi connection attempt fails during initialization, the device shall display the message "Connection attempt {connection attempt number starting at 1} failed.\nRetrying in 30 seconds".
* WHEN Wifi is connected during initialization, the device SHALL sync the clock via NTP in the Vienna, Austria timezone (CET/CEST with DST).

# Normal operating behavior

* The device SHALL resync the clock via NTP at least once per day. Observation showed the target development board clock drifts ~1.8 seconds per day.
* The device SHALL fetch departures for line from the official Wiener Linien OGD realtime API using up to two RBL stop identifiers, after successful connection and every 30 seconds after that.
* The device SHALL prefer data from the API that represents realtime departure information over scheduled departures.
* The device SHALL use HTTPS for the API request and MAY skip certificate validation.
* The device SHALL take the next departure (countdown in minutes) for each of up to 2 directions from the response.

* WHEN clock and departure times have been read, the device SHALL display them.
* The display SHALL show a configurable header on the top left, the current time as bold 24 hour format HH:MM on the top right, and a horizontal line below the header.
* For each direction, the display SHALL show "-> {destination}" and below it "{N} min - {HH:MM}", where HH:MM is the departure's wall-clock time and N is the minutes until that time remaining.
* The wall-clock departure times SHALL line up in a fixed column whether the minute count has 1 or 2 digits.
* The display SHALL do a partial refresh on updates, to avoid the flashing of a full refresh.
* The display SHALL do a full refresh on the first update after power on and on every 10th update, to clear the ghosting partial refreshes leave.
* The device SHALL power down the display controller between updates to conserve power.

# Error handling

* IF the device experiences an error after initialization, it should gracefully continue to show the next cached departure time that was already fetched until that departure time has passed.
* IF the device no longer has a cached departure time scheduled in the future, it should show only the error header.
* IF the device experiences an error, it should replace the normal header line with an error code to indicate to the user the data is stale and explain why.
* IF the device is no longer connected to Wi-Fi, it should indicate so via the header error "Err: no Wi-Fi".
* IF the device is no longer connected to Wi-Fi, it should attempt to reconnect every 30 seconds.
* IF the device failed to resync NTP time data, it should indicate so via the header error "Err: no time sync".
* IF the device failed to resync NTP time data, it should attempt to resync time data every 30 seconds.
* IF the device failed to fetch departure data from the API, it should indicate so via the header error "Err: no API fetch".
* IF the device failed to fetch departure data from the API, it should attempt to fetch the data again every 30 seconds.
* IF the device failed to parse departure data from the API, it should indicate so via the header error "Err: no API parse".
* IF the device failed to parse departure data from the API, it should attempt to fetch the data again every 30 seconds.
* IF the device has no departures to be displayed due to error or night mode, the clock is replaced with "--:--" to reduce display redraws while not showing stale time.


# Night mode

* WHEN a valid and parsed response contain no departures, the device SHALL enter night mode display the message "No upcoming departures".
* WHILE in night mode, the device SHALL keep polling the API every 120 seconds and SHALL NOT redraw the display in order to increase display lifetime and reduce power usage.
* WHEN an API response while night mode contains departures, the device SHALL exit night mode and enter normal operation by displaying them.

