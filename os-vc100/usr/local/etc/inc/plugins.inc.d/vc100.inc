<?php

function vc100_enabled()
{
    global $config;
    return isset($config['OPNsense']['VC100']['general']['Enabled']) &&
        $config['OPNsense']['VC100']['general']['Enabled'] == 1;
}

function vc100_services()
{
    $services = array();
    if (!vc100_enabled()) {
        return $services;
    }

    $services[] = array(
        'description' => gettext('VC100 Wireless Controller'),
        'pidfile' => '/var/run/vc100.pid',
        'configd' => array(
            'restart' => array('vc100 restart'),
            'start' => array('vc100 start'),
            'stop' => array('vc100 stop'),
        ),
        'name' => 'vc100',
    );

    return $services;
}

function vc100_xmlrpc_sync()
{
    $result = array();
    $result['id'] = 'vc100';
    $result['section'] = 'OPNsense.VC100';
    $result['description'] = gettext('VC100 Wireless Controller');
    $result['services'] = ['vc100'];
    return array($result);
}