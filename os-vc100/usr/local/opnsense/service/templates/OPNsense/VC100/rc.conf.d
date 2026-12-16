{% if helpers.exists('OPNsense.VC100.general.Enabled') and OPNsense.VC100.general.Enabled|default("0") == "1" %}
vc100_enable="YES"
{% else %}
vc100_enable="NO"
{% endif %}