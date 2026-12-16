<?php

namespace OPNsense\VC100;

class IndexController extends \OPNsense\Base\IndexController
{
    public function indexAction()
    {
        $this->view->pick('OPNsense/VC100/index');
        $this->view->generalForm = $this->getForm("general");
    }
}